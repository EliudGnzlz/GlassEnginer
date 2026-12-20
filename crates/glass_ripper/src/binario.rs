//! Lector de SerializedFile binario de Unity.
//!
//! Decodifica cada objeto con su type tree a `DocumentoUnity`, con la misma
//! forma que produce el parser UnityYAML (mapa de campos, secuencias para
//! vectores/maps, referencias `{fileID: N}` o `{fileID, guid, type}`).
//!
//! Soporta versiones 9..=22 con type tree blob (v>=12) o recursivo antiguo
//! (v9..v11). Cualquier entrada corrupta devuelve `Err(String)` en español;
//! nunca se hace `unwrap` ni se reserva memoria a partir de longitudes sin
//! validar contra los bytes restantes.

use crate::documentos::DocumentoUnity;
use serde_yaml::{Mapping, Number, Value};

const PROF_MAX: usize = 128;
/// Por encima de este tamaño los TypelessData se descartan (secuencia vacía)
/// para no agotar memoria con blobs enormes; nunca se reserva por la longitud
/// declarada sin validarla antes contra los bytes restantes.
const MAX_TYPELESS_SECUENCIA: usize = 1_048_576;
const MAX_ARRAY_VACIO: usize = 100_000;

// ---------------------------------------------------------------------------
// API pública
// ---------------------------------------------------------------------------

/// Comprueba si `bytes` parece un SerializedFile coherente (versión 9..=22,
/// tamaños razonables y dataOffset dentro del archivo).
pub fn es_serialized_file(bytes: &[u8]) -> bool {
    let Ok(cab) = interpretar_cabecera(bytes) else {
        return false;
    };
    let len = bytes.len() as u64;
    if cab.metadata_size > len {
        return false;
    }
    if cab.data_offset > len {
        return false;
    }
    if (cab.data_offset as usize) < cab.metadata_start {
        return false;
    }
    cab.file_size == len || cab.data_offset <= len
}

/// Decodifica todos los objetos de un SerializedFile binario a documentos.
pub fn documentos_binarios(bytes: &[u8]) -> Result<Vec<DocumentoUnity>, String> {
    let cab = interpretar_cabecera(bytes)?;
    let len = bytes.len();
    if cab.metadata_size > len as u64 {
        return Err(format!(
            "cabecera SerializedFile corrupta: metadataSize {} mayor que el archivo ({} bytes)",
            cab.metadata_size, len
        ));
    }
    let data_off = cab.data_offset as usize;
    if cab.data_offset > len as u64 || data_off < cab.metadata_start {
        return Err(format!(
            "cabecera SerializedFile incoherente: dataOffset {} fuera del archivo de {} bytes",
            cab.data_offset, len
        ));
    }

    let mut lec = Lector::nuevo(
        &bytes[cab.metadata_start..data_off],
        cab.grande,
        cab.metadata_start,
    );

    if cab.version >= 7 {
        let _version_unity = lec.cstr()?;
    }
    if cab.version >= 8 {
        let _plataforma = lec.i32()?;
    }

    let enable_type_tree = if cab.version >= 13 {
        lec.u8()? != 0
    } else {
        // Decisión v<13: Unity 4.5 (v9) incluye el bool enableTypeTree tras
        // targetPlatform aunque la documentación lo sitúe en v>=13. Si el
        // siguiente byte es 0/1 y los 4 bytes posteriores forman un count de
        // tipos plausible, lo consumimos como enableTypeTree; si no, es ya el
        // count de tipos.
        let restantes = lec.restantes();
        let mut enable = true;
        if restantes >= 5 {
            let b = lec.datos[lec.pos];
            if b <= 1 {
                let mut cuenta_bytes = [0u8; 4];
                cuenta_bytes.copy_from_slice(&lec.datos[lec.pos + 1..lec.pos + 5]);
                let cuenta = if lec.grande {
                    i32::from_be_bytes(cuenta_bytes)
                } else {
                    i32::from_le_bytes(cuenta_bytes)
                };
                if cuenta >= 0 {
                    let maximo = (restantes - 5) / 4;
                    if (cuenta as usize) <= maximo {
                        lec.pos += 1;
                        enable = b != 0;
                    }
                }
            }
        }
        enable
    };
    if !enable_type_tree {
        return Err(
            "SerializedFile sin type tree (enableTypeTree=false): no se puede decodificar de forma general"
                .to_string(),
        );
    }

    // Tipos
    let n_tipos = lec.i32()?;
    if n_tipos < 0 {
        return Err(format!("número de tipos inválido: {}", n_tipos));
    }
    let n_tipos_usize = n_tipos as usize;
    if n_tipos_usize > lec.restantes() / 4 {
        return Err(format!("número de tipos corrupto: {}", n_tipos));
    }
    let mut tipos = Vec::with_capacity(n_tipos_usize.min(4096));
    for _ in 0..n_tipos_usize {
        tipos.push(leer_tipo_serializado(&mut lec, cab.version, true)?);
    }

    // bigIDEnabled (v7..v13): si está activo, pathID es i64 en vez de i32.
    let big_id = if (7..14).contains(&cab.version) {
        lec.i32()? != 0
    } else {
        false
    };

    // Objetos (cabeceras)
    let n_objetos = lec.i32()?;
    if n_objetos < 0 {
        return Err(format!("número de objetos inválido: {}", n_objetos));
    }
    let n_objetos_usize = n_objetos as usize;
    if n_objetos_usize > lec.restantes() / 8 {
        return Err(format!("número de objetos corrupto: {}", n_objetos));
    }
    let mut objetos = Vec::with_capacity(n_objetos_usize.min(4096));
    for _ in 0..n_objetos_usize {
        if cab.version >= 14 {
            lec.alinear4();
        }
        let file_id = if cab.version >= 14 || big_id {
            lec.i64()?
        } else {
            lec.i32()? as i64
        };
        let byte_start = if cab.version >= 22 {
            lec.i64()?
        } else {
            lec.u32()? as i64
        };
        let byte_size = lec.u32()?;
        let type_id = lec.i32()?;

        let (clase, idx_tipo) = if cab.version >= 16 {
            if type_id < 0 || type_id as usize >= tipos.len() {
                return Err(format!(
                    "objeto fileID {}: typeId {} fuera de rango ({} tipos)",
                    file_id,
                    type_id,
                    tipos.len()
                ));
            }
            let idx = type_id as usize;
            (tipos[idx].class_id, idx)
        } else {
            // v<16: typeId es classId y hay un classId i16 extra. Resolvemos
            // de forma robusta si typeId fuese índice en alguna variante.
            let class_id_extra = lec.i16()?;
            let clase_candidata = if class_id_extra > 0 {
                class_id_extra as i32
            } else {
                type_id
            };
            let mut idx = None;
            if type_id >= 0 {
                if let Some(t) = tipos.get(type_id as usize) {
                    if class_id_extra <= 0 || t.class_id == class_id_extra as i32 {
                        idx = Some(type_id as usize);
                    }
                }
            }
            if idx.is_none() {
                idx = tipos.iter().position(|t| t.class_id == clase_candidata);
            }
            if idx.is_none() {
                idx = tipos.iter().position(|t| t.class_id == type_id);
            }
            let idx = idx.ok_or_else(|| {
                format!(
                    "objeto fileID {}: no hay type tree para la clase {}",
                    file_id, clase_candidata
                )
            })?;
            let clase = if class_id_extra > 0 {
                class_id_extra as i32
            } else {
                tipos[idx].class_id
            };
            (clase, idx)
        };

        if cab.version <= 16 {
            let _is_destroyed = lec.i16()?;
        }
        let stripped_objeto = if cab.version >= 15 && cab.version < 17 {
            lec.u8()? != 0
        } else {
            false
        };

        if byte_start < 0 {
            return Err(format!(
                "objeto clase {} fileID {}: byteStart negativo ({})",
                clase, file_id, byte_start
            ));
        }
        let inicio = data_off
            .checked_add(byte_start as usize)
            .ok_or_else(|| {
                format!(
                    "objeto clase {} fileID {}: byteStart desbordado",
                    clase, file_id
                )
            })?;
        let tam = byte_size as usize;
        let fin = inicio.checked_add(tam).ok_or_else(|| {
            format!(
                "objeto clase {} fileID {}: tamaño desbordado",
                clase, file_id
            )
        })?;
        if fin > len {
            return Err(format!(
                "objeto clase {} fileID {}: datos fuera del archivo (inicio {}, tamaño {}, archivo {} bytes)",
                clase, file_id, inicio, tam, len
            ));
        }

        objetos.push(ObjInfo {
            file_id,
            inicio,
            byte_size: tam,
            idx_tipo,
            clase,
            stripped_objeto,
        });
    }

    // scriptTypes (v>=11)
    if cab.version >= 11 {
        let n_scripts = lec.i32()?;
        if n_scripts < 0 {
            return Err(format!("número de scriptTypes inválido: {}", n_scripts));
        }
        let n = n_scripts as usize;
        if n > lec.restantes() / 8 {
            return Err("número de scriptTypes corrupto".to_string());
        }
        for _ in 0..n {
            let _local_file_index = lec.i32()?;
            if cab.version >= 14 {
                let _local_id = lec.i64()?;
            } else {
                let _local_id = lec.i32()?;
            }
        }
    }

    // Externos
    let n_externos = lec.i32()?;
    if n_externos < 0 {
        return Err(format!("número de externos inválido: {}", n_externos));
    }
    let n_ext = n_externos as usize;
    if n_ext > lec.restantes() / 22 {
        return Err("número de externos corrupto".to_string());
    }
    let mut externos = Vec::with_capacity(n_ext.min(4096));
    for _ in 0..n_ext {
        if cab.version >= 6 {
            let _vacio = lec.cstr()?;
        }
        let guid_bytes = lec.leer_bytes(16)?;
        let mut guid = String::with_capacity(32);
        const HEX: &[u8; 16] = b"0123456789abcdef";
        for &b in guid_bytes {
            // GUID canónico = nibble-swap de cada byte.
            let canon = (b >> 4) | (b << 4);
            guid.push(HEX[(canon >> 4) as usize] as char);
            guid.push(HEX[(canon & 0x0f) as usize] as char);
        }
        let tipo = lec.i32()?;
        let _ruta = lec.cstr()?;
        externos.push(Externo { guid, tipo });
    }

    // refTypes (v>=20): SerializedType completo + 3 cstr
    let mut ref_tipos: Vec<TipoReferenciado> = Vec::new();
    if cab.version >= 20 {
        let n_ref = lec.i32()?;
        if n_ref < 0 {
            return Err(format!("número de refTypes inválido: {}", n_ref));
        }
        let n = n_ref as usize;
        if n > lec.restantes() / 8 {
            return Err("número de refTypes corrupto".to_string());
        }
        for _ in 0..n {
            // Los refTypes no llevan dependencias de tipo: tras el arbol van
            // directamente clase/namespace/assembly (verificado en URP).
            let t = leer_tipo_serializado(&mut lec, cab.version, false)?;
            let clase = lec.cstr()?;
            let namespace = lec.cstr()?;
            let assembly = lec.cstr()?;
            ref_tipos.push(TipoReferenciado {
                clase,
                namespace,
                assembly,
                root: t.root,
            });
        }
    }

    // userInformation (v>=5)
    if cab.version >= 5 {
        let _info = lec.cstr()?;
    }

    // Decodificación de cada objeto con su type tree
    let ctx = Contexto {
        externos: &externos,
        ref_tipos: &ref_tipos,
    };
    let mut docs = Vec::with_capacity(objetos.len().min(4096));
    for obj in &objetos {
        let tipo = &tipos[obj.idx_tipo];
        let fin = obj.inicio + obj.byte_size;
        let mut lobj = Lector::nuevo(&bytes[obj.inicio..fin], cab.grande, obj.inicio);
        let valor = decodificar_campo(&tipo.root, &mut lobj, &ctx, 0).map_err(|e| {
            format!(
                "objeto clase {} fileID {}: {}",
                obj.clase, obj.file_id, e
            )
        })?;
        let sobrantes = lobj.restantes();
        // Se tolera únicamente padding final de alineación a 4 (0..=3 bytes)
        // incluido en byteSize; cualquier otro sobrante es error.
        if sobrantes > 3 {
            return Err(format!(
                "objeto clase {} fileID {}: {} bytes sobrantes sin consumir (se esperaba consumir byteSize exacto)",
                obj.clase, obj.file_id, sobrantes
            ));
        }
        let nombre = if tipo.root.tipo.is_empty() || tipo.root.tipo.starts_with("common_") {
            nombre_por_clase(obj.clase)
        } else {
            tipo.root.tipo.clone()
        };
        docs.push(DocumentoUnity {
            clase: obj.clase,
            file_id: obj.file_id,
            stripped: tipo.stripped || obj.stripped_objeto,
            valor,
            nombre,
        });
    }

    Ok(docs)
}

// ---------------------------------------------------------------------------
// Cabecera y lectura de bajo nivel
// ---------------------------------------------------------------------------

struct Cabecera {
    version: u32,
    metadata_size: u64,
    file_size: u64,
    data_offset: u64,
    metadata_start: usize,
    grande: bool,
}

fn interpretar_cabecera(bytes: &[u8]) -> Result<Cabecera, String> {
    if bytes.len() < 16 {
        return Err("archivo demasiado corto para ser un SerializedFile".to_string());
    }
    let mut l = Lector::nuevo(bytes, true, 0);
    let meta32 = l.u32()?;
    let file32 = l.u32()?;
    let version = l.u32()?;
    let data32 = l.u32()?;
    if !(9..=22).contains(&version) {
        return Err(format!(
            "versión SerializedFile no soportada: {} (se soportan 9..=22)",
            version
        ));
    }
    let (metadata_size, file_size, data_offset, metadata_start, endian) = if version >= 22 {
        let m = l.i64()?;
        let f = l.i64()?;
        let d = l.i64()?;
        let e = l.u8()?;
        let _reservado = l.leer_bytes(7)?;
        (m, f, d, 48usize, e)
    } else {
        let e = l.u8()?;
        let _reservado = l.leer_bytes(3)?;
        (meta32 as i64, file32 as i64, data32 as i64, 20usize, e)
    };
    let grande = match endian {
        0 => false,
        1 => true,
        otro => {
            return Err(format!(
                "endian desconocido en cabecera: {} (se esperaba 0 o 1)",
                otro
            ))
        }
    };
    if metadata_size < 0 || file_size < 0 || data_offset < 0 {
        return Err("cabecera SerializedFile con tamaños negativos".to_string());
    }
    Ok(Cabecera {
        version,
        metadata_size: metadata_size as u64,
        file_size: file_size as u64,
        data_offset: data_offset as u64,
        metadata_start,
        grande,
    })
}

struct Lector<'a> {
    datos: &'a [u8],
    pos: usize,
    grande: bool,
    /// Posición absoluta del inicio de `datos` en el archivo (para alinear igual
    /// que Unity: a múltiplos de 4 absolutos).
    base: usize,
}

impl<'a> Lector<'a> {
    fn nuevo(datos: &'a [u8], grande: bool, base: usize) -> Self {
        Lector {
            datos,
            pos: 0,
            grande,
            base,
        }
    }

    fn restantes(&self) -> usize {
        self.datos.len().saturating_sub(self.pos)
    }

    fn asegurar(&self, n: usize) -> Result<(), String> {
        if n > self.restantes() {
            Err(format!(
                "lectura truncada: se pidieron {} bytes y quedan {}",
                n,
                self.restantes()
            ))
        } else {
            Ok(())
        }
    }

    fn leer_bytes(&mut self, n: usize) -> Result<&'a [u8], String> {
        self.asegurar(n)?;
        let ini = self.pos;
        self.pos += n;
        Ok(&self.datos[ini..ini + n])
    }

    fn u8(&mut self) -> Result<u8, String> {
        self.asegurar(1)?;
        let v = self.datos[self.pos];
        self.pos += 1;
        Ok(v)
    }

    fn u16(&mut self) -> Result<u16, String> {
        let b = self.leer_bytes(2)?;
        let a = [b[0], b[1]];
        Ok(if self.grande {
            u16::from_be_bytes(a)
        } else {
            u16::from_le_bytes(a)
        })
    }

    fn i16(&mut self) -> Result<i16, String> {
        let b = self.leer_bytes(2)?;
        let a = [b[0], b[1]];
        Ok(if self.grande {
            i16::from_be_bytes(a)
        } else {
            i16::from_le_bytes(a)
        })
    }

    fn u32(&mut self) -> Result<u32, String> {
        let b = self.leer_bytes(4)?;
        let a = [b[0], b[1], b[2], b[3]];
        Ok(if self.grande {
            u32::from_be_bytes(a)
        } else {
            u32::from_le_bytes(a)
        })
    }

    fn i32(&mut self) -> Result<i32, String> {
        let b = self.leer_bytes(4)?;
        let a = [b[0], b[1], b[2], b[3]];
        Ok(if self.grande {
            i32::from_be_bytes(a)
        } else {
            i32::from_le_bytes(a)
        })
    }

    fn u64(&mut self) -> Result<u64, String> {
        let b = self.leer_bytes(8)?;
        let a = [b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]];
        Ok(if self.grande {
            u64::from_be_bytes(a)
        } else {
            u64::from_le_bytes(a)
        })
    }

    fn i64(&mut self) -> Result<i64, String> {
        let b = self.leer_bytes(8)?;
        let a = [b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]];
        Ok(if self.grande {
            i64::from_be_bytes(a)
        } else {
            i64::from_le_bytes(a)
        })
    }

    fn f32(&mut self) -> Result<f32, String> {
        let bits = self.u32()?;
        Ok(f32::from_bits(bits))
    }

    fn f64(&mut self) -> Result<f64, String> {
        let bits = self.u64()?;
        Ok(f64::from_bits(bits))
    }

    fn cstr(&mut self) -> Result<String, String> {
        let inicio = self.pos;
        while self.pos < self.datos.len() {
            if self.datos[self.pos] == 0 {
                let rebanada = &self.datos[inicio..self.pos];
                self.pos += 1;
                return Ok(String::from_utf8_lossy(rebanada).into_owned());
            }
            self.pos += 1;
        }
        Err("cadena sin terminador nulo (archivo truncado)".to_string())
    }

    /// Alinea la posición a múltiplo de 4 absoluto (relativo a `base`). Si la
    /// alineación excediese el final de la rebanada se limita al final.
    fn alinear4(&mut self) {
        let absoluto = self.base.saturating_add(self.pos);
        let nuevo_abs = (absoluto + 3) & !3;
        let nuevo = nuevo_abs.saturating_sub(self.base);
        if nuevo > self.datos.len() {
            self.pos = self.datos.len();
        } else {
            self.pos = nuevo;
        }
    }
}

// ---------------------------------------------------------------------------
// Types trees y tipos serializados
// ---------------------------------------------------------------------------

struct TipoSerializado {
    class_id: i32,
    stripped: bool,
    root: Nodo,
}

struct Externo {
    guid: String,
    tipo: i32,
}

struct ObjInfo {
    file_id: i64,
    inicio: usize,
    byte_size: usize,
    idx_tipo: usize,
    clase: i32,
    stripped_objeto: bool,
}

struct Nodo {
    tipo: String,
    nombre: String,
    byte_size: i32,
    meta_flags: i32,
    hijos: Vec<Nodo>,
}

struct NodoBlob {
    nivel: u8,
    off_tipo: u32,
    off_nombre: u32,
    byte_size: i32,
    meta_flags: i32,
}

fn leer_tipo_serializado(
    lec: &mut Lector,
    version: u32,
    con_dependencias: bool,
) -> Result<TipoSerializado, String> {
    let class_id = lec.i32()?;
    let stripped = if version >= 16 { lec.u8()? != 0 } else { false };
    let script_type_index: i16 = if version >= 17 { lec.i16()? } else { -1 };
    if version >= 13 {
        if class_id == 114 || script_type_index >= 0 {
            let _script_id = lec.leer_bytes(16)?;
        }
        let _old_type_hash = lec.leer_bytes(16)?;
    }
    let root = if version >= 12 {
        leer_arbol_blob(lec, version)?
    } else {
        leer_arbol_antiguo(lec, 0)?
    };
    if con_dependencias && version >= 21 {
        let n = lec.i32()?;
        if n < 0 {
            return Err("dependencias de tipo negativas".to_string());
        }
        let n_usize = n as usize;
        if n_usize > lec.restantes() / 4 {
            return Err("dependencias de tipo corruptas".to_string());
        }
        for _ in 0..n_usize {
            let _dep = lec.i32()?;
        }
    }
    Ok(TipoSerializado {
        class_id,
        stripped,
        root,
    })
}

fn leer_arbol_blob(lec: &mut Lector, version: u32) -> Result<Nodo, String> {
    let n_nodos = lec.i32()?;
    if n_nodos < 0 {
        return Err("type tree con número de nodos negativo".to_string());
    }
    let n = n_nodos as usize;
    if n == 0 {
        return Err("type tree sin nodos".to_string());
    }
    let tam_nodo = if version >= 19 { 32usize } else { 24usize };
    let restantes = lec.restantes();
    let necesario = n.checked_mul(tam_nodo).ok_or_else(|| {
        "type tree con número de nodos desbordado".to_string()
    })?;
    if necesario > restantes {
        return Err("type tree truncado o con número de nodos corrupto".to_string());
    }
    // Formato blob: nNodos, tamBufferCadenas, nodos, buffer de cadenas.
    let tam_sbuf = lec.i32()?;
    if tam_sbuf < 0 {
        return Err("buffer de cadenas del type tree con tamaño negativo".to_string());
    }
    let tam_sbuf = tam_sbuf as usize;
    if tam_sbuf > lec.restantes() {
        return Err("buffer de cadenas del type tree truncado".to_string());
    }
    let mut nodos = Vec::with_capacity(n.min(4096));
    for _ in 0..n {
        let _version_nodo = lec.u16()?;
        let nivel = lec.u8()?;
        let _tipo_flags = lec.u8()?;
        let off_tipo = lec.u32()?;
        let off_nombre = lec.u32()?;
        let byte_size = lec.i32()?;
        let _index = lec.i32()?;
        let meta_flags = lec.i32()?;
        if version >= 19 {
            let _ref_type_hash = lec.u64()?;
        }
        nodos.push(NodoBlob {
            nivel,
            off_tipo,
            off_nombre,
            byte_size,
            meta_flags,
        });
    }
    let sbuf = lec.leer_bytes(tam_sbuf)?;
    let mut idx = 0usize;
    let raiz = construir_blob(&nodos, &mut idx, 0, sbuf)?;
    if idx != nodos.len() {
        return Err("type tree con nodos sobrantes".to_string());
    }
    Ok(raiz)
}

fn construir_blob(
    nodos: &[NodoBlob],
    idx: &mut usize,
    nivel: u8,
    sbuf: &[u8],
) -> Result<Nodo, String> {
    if nivel as usize > PROF_MAX {
        return Err("type tree demasiado profundo".to_string());
    }
    if *idx >= nodos.len() {
        return Err("type tree truncado".to_string());
    }
    let nb = &nodos[*idx];
    if nb.nivel != nivel {
        return Err(format!(
            "type tree inconsistente: nivel {} encontrado, se esperaba {}",
            nb.nivel, nivel
        ));
    }
    *idx += 1;
    let mut hijos = Vec::new();
    while *idx < nodos.len() {
        let siguiente = nodos[*idx].nivel;
        if siguiente <= nivel {
            break;
        }
        if siguiente != nivel + 1 {
            return Err("type tree con salto de nivel".to_string());
        }
        hijos.push(construir_blob(nodos, idx, nivel + 1, sbuf)?);
    }
    Ok(Nodo {
        tipo: resolver_cadena(nb.off_tipo, sbuf),
        nombre: resolver_cadena(nb.off_nombre, sbuf),
        byte_size: nb.byte_size,
        meta_flags: nb.meta_flags,
        hijos,
    })
}

fn leer_arbol_antiguo(lec: &mut Lector, prof: usize) -> Result<Nodo, String> {
    if prof > PROF_MAX {
        return Err("type tree antiguo demasiado profundo".to_string());
    }
    let tipo = lec.cstr()?;
    let nombre = lec.cstr()?;
    let byte_size = lec.i32()?;
    let _index = lec.i32()?;
    let _type_flags = lec.i32()?;
    let _version_nodo = lec.i32()?;
    let meta_flags = lec.i32()?;
    let n_hijos = lec.i32()?;
    if n_hijos < 0 {
        return Err("type tree antiguo con número de hijos negativo".to_string());
    }
    let n = n_hijos as usize;
    if n > lec.restantes() / 26 {
        return Err("type tree antiguo truncado o con hijos corruptos".to_string());
    }
    let mut hijos = Vec::with_capacity(n.min(1024));
    for _ in 0..n {
        hijos.push(leer_arbol_antiguo(lec, prof + 1)?);
    }
    Ok(Nodo {
        tipo,
        nombre,
        byte_size,
        meta_flags,
        hijos,
    })
}

fn resolver_cadena(offset: u32, sbuf: &[u8]) -> String {
    if offset & 0x8000_0000 != 0 {
        let idx = offset & 0x7FFF_FFFF;
        match cadena_comun(idx) {
            Some(s) => s.to_string(),
            None => format!("common_{}", idx),
        }
    } else {
        let ini = offset as usize;
        if ini >= sbuf.len() {
            return format!("common_{}", offset);
        }
        let mut fin = ini;
        while fin < sbuf.len() && sbuf[fin] != 0 {
            fin += 1;
        }
        if fin >= sbuf.len() {
            return String::from_utf8_lossy(&sbuf[ini..]).into_owned();
        }
        String::from_utf8_lossy(&sbuf[ini..fin]).into_owned()
    }
}

// Tabla fija de cadenas comunes de Unity (offsets verificados en el paquete).
fn cadena_comun(idx: u32) -> Option<&'static str> {
    Some(match idx {
        19 => "AnimationCurve",
        49 => "Array",
        55 => "Base",
        60 => "BitField",
        76 => "bool",
        81 => "char",
        86 => "ColorRGBA",
        106 => "data",
        138 => "FastPropertyName",
        155 => "first",
        161 => "float",
        172 => "GameObject",
        208 => "GUID",
        222 => "int",
        241 => "map",
        245 => "Matrix4x4f",
        263 => "MonoBehaviour",
        299 => "m_Curve",
        307 => "m_EditorClassIdentifier",
        331 => "m_EditorHideFlags",
        349 => "m_Enabled",
        374 => "m_GameObject",
        427 => "m_Name",
        434 => "m_ObjectHideFlags",
        452 => "m_PrefabParentObject",
        469 => "m_PrefabInternal",
        490 => "m_Script",
        499 => "m_StaticEditorFlags",
        543 => "pair",
        548 => "PPtr<Component>",
        564 => "PPtr<GameObject>",
        581 => "PPtr<Material>",
        596 => "PPtr<RenderPipelineAsset>",
        616 => "PPtr<MonoScript>",
        633 => "PPtr<Object>",
        646 => "PPtr<Prefab>",
        659 => "PPtr<Sprite>",
        688 => "PPtr<Texture>",
        702 => "PPtr<Texture2D>",
        718 => "PPtr<Transform>",
        741 => "Quaternionf",
        778 => "second",
        795 => "size",
        800 => "SInt16",
        814 => "SInt64",
        821 => "SInt8",
        894 => "TypelessData",
        // 827 es "staticvector" (12 caracteres: el siguiente común,
        // "string", empieza en 840); estaba como "UInt16" duplicado del
        // 907 y los campos staticvector de LightProbes (oclusión) no se
        // decodificaban como array: sobraban miles de bytes del objeto.
        827 => "staticvector",
        840 => "string",
        884 => "Transform",
        907 => "UInt16",
        928 => "UInt8",
        934 => "UInt32",
        981 => "vector",
        988 => "Vector2f",
        997 => "Vector3f",
        1006 => "Vector4f",
        1042 => "Gradient",
        1093 => "m_CorrespondingSourceObject",
        1121 => "m_PrefabInstance",
        1138 => "m_PrefabAsset",
        1161 => "Hash128",
        _ => return None,
    })
}

fn nombre_por_clase(clase: i32) -> String {
    let nombre = match clase {
        1 => "GameObject",
        4 => "Transform",
        20 => "Camera",
        21 => "Material",
        23 => "MeshRenderer",
        33 => "MeshFilter",
        54 => "Rigidbody",
        64 => "MeshCollider",
        65 => "BoxCollider",
        81 => "AudioListener",
        82 => "AudioSource",
        91 => "AnimatorController",
        95 => "Animator",
        108 => "Light",
        114 => "MonoBehaviour",
        137 => "SkinnedMeshRenderer",
        143 => "CharacterController",
        146 => "WheelCollider",
        198 => "ParticleSystem",
        199 => "ParticleSystemRenderer",
        212 => "SpriteRenderer",
        222 => "CanvasRenderer",
        223 => "Canvas",
        225 => "CanvasGroup",
        224 => "RectTransform",
        1773428102 => "ParentConstraint",
        895512359 => "AimConstraint",
        1818360608 => "PositionConstraint",
        1818360609 => "RotationConstraint",
        1818360610 => "ScaleConstraint",
        1001 => "PrefabInstance",
        _ => return format!("Clase{}", clase),
    };
    nombre.to_string()
}

// ---------------------------------------------------------------------------
// Decodificación de valores
// ---------------------------------------------------------------------------

struct TipoReferenciado {
    clase: String,
    namespace: String,
    assembly: String,
    root: Nodo,
}

struct Contexto<'a> {
    externos: &'a [Externo],
    ref_tipos: &'a [TipoReferenciado],
}

fn numero_i64(v: i64) -> Value {
    if v >= 0 {
        Value::Number(Number::from(v as u64))
    } else {
        Value::Number(Number::from(v))
    }
}

fn numero_u64(v: u64) -> Value {
    Value::Number(Number::from(v))
}

fn numero_flotante(v: f64) -> Value {
    if v.is_finite() {
        Value::Number(Number::from(v))
    } else if v.is_nan() {
        Value::String("NaN".to_string())
    } else if v > 0.0 {
        Value::String("Infinity".to_string())
    } else {
        Value::String("-Infinity".to_string())
    }
}

fn tamano_primitivo(tipo: &str) -> Option<usize> {
    match tipo {
        "bool" | "SInt8" | "UInt8" | "char" => Some(1),
        "SInt16" | "UInt16" => Some(2),
        "SInt32" | "UInt32" | "int" | "unsigned int" | "float" => Some(4),
        "SInt64" | "UInt64" | "long long" | "unsigned long long" | "double" => Some(8),
        _ => None,
    }
}

fn decodificar_primitivo(tipo: &str, lec: &mut Lector) -> Result<Value, String> {
    match tipo {
        "bool" => {
            let b = lec.u8()?;
            Ok(Value::Bool(b != 0))
        }
        "SInt8" => {
            let v = lec.u8()? as i8;
            Ok(numero_i64(v as i64))
        }
        "UInt8" => {
            let v = lec.u8()?;
            Ok(numero_u64(v as u64))
        }
        "char" => {
            let v = lec.u8()?;
            Ok(numero_u64(v as u64))
        }
        "SInt16" | "UInt16" => {
            let v = lec.u16()?;
            if tipo == "SInt16" {
                Ok(numero_i64(v as i16 as i64))
            } else {
                Ok(numero_u64(v as u64))
            }
        }
        "SInt32" | "int" => {
            let v = lec.i32()?;
            Ok(numero_i64(v as i64))
        }
        "UInt32" | "unsigned int" => {
            let v = lec.u32()?;
            Ok(numero_u64(v as u64))
        }
        "SInt64" | "long long" => {
            let v = lec.i64()?;
            Ok(numero_i64(v))
        }
        "UInt64" | "unsigned long long" => {
            let v = lec.u64()?;
            Ok(numero_u64(v))
        }
        "float" => {
            let f = lec.f32()? as f64;
            Ok(numero_flotante(f))
        }
        "double" => {
            let f = lec.f64()?;
            Ok(numero_flotante(f))
        }
        _ => Err(format!("tipo primitivo desconocido: {}", tipo)),
    }
}

fn es_nodo_array(n: &Nodo) -> bool {
    if n.tipo == "Array" {
        return true;
    }
    if n.hijos.len() != 2 {
        return false;
    }
    let tiene_size = n.hijos.iter().any(|h| h.nombre == "size");
    let tiene_data = n.hijos.iter().any(|h| h.nombre == "data");
    tiene_size && tiene_data
}

fn buscar_hijo_array(n: &Nodo) -> Option<&Nodo> {
    n.hijos.iter().find(|h| es_nodo_array(h))
}

fn es_pptr(nodo: &Nodo) -> bool {
    if nodo.tipo.starts_with("PPtr<") {
        return true;
    }
    if nodo.hijos.len() != 2 {
        return false;
    }
    let a = &nodo.hijos[0];
    let b = &nodo.hijos[1];
    if a.nombre == "m_FileID" && b.nombre == "m_PathID" {
        return true;
    }
    if nodo.tipo == "pair" || a.nombre == "first" || b.nombre == "second" {
        return false;
    }
    let nombre_permitido = |s: &str| s.is_empty() || s.starts_with("common_");
    if !nombre_permitido(&a.nombre) || !nombre_permitido(&b.nombre) {
        return false;
    }
    let a4 = a.hijos.is_empty()
        && (tamano_primitivo(&a.tipo) == Some(4)
            || (a.byte_size == 4 && a.tipo.starts_with("common_")));
    let b8 = b.hijos.is_empty()
        && (tamano_primitivo(&b.tipo) == Some(8)
            || (b.byte_size == 8 && b.tipo.starts_with("common_")));
    if a4 && b8 {
        return true;
    }
    let b4 = b.hijos.is_empty()
        && (tamano_primitivo(&b.tipo) == Some(4)
            || (b.byte_size == 4 && b.tipo.starts_with("common_")));
    a4 && b4 && nodo.tipo.starts_with("common_") && nodo.byte_size == 8
}

fn leer_entero_de_nodo(nodo: &Nodo, lec: &mut Lector) -> Result<i64, String> {
    let tam = tamano_primitivo(&nodo.tipo).unwrap_or_else(|| {
        if nodo.byte_size > 0 {
            nodo.byte_size as usize
        } else {
            4
        }
    });
    let v = match tam {
        1 => lec.u8()? as i8 as i64,
        2 => lec.u16()? as i16 as i64,
        4 => lec.i32()? as i64,
        8 => lec.i64()?,
        otro => {
            return Err(format!(
                "campo '{}' de PPtr con tamaño {} no soportado",
                nodo.nombre, otro
            ))
        }
    };
    if (nodo.meta_flags & 0x4000) != 0 {
        lec.alinear4();
    }
    Ok(v)
}

fn decodificar_pptr(
    nodo: &Nodo,
    lec: &mut Lector,
    ctx: &Contexto,
) -> Result<Value, String> {
    if nodo.hijos.len() != 2 {
        return Err(format!(
            "PPtr con {} campos (se esperaban 2: m_FileID y m_PathID)",
            nodo.hijos.len()
        ));
    }
    let (file_id, path_id) =
        if nodo.hijos[0].nombre == "m_PathID" && nodo.hijos[1].nombre == "m_FileID" {
            let p = leer_entero_de_nodo(&nodo.hijos[0], lec)?;
            let f = leer_entero_de_nodo(&nodo.hijos[1], lec)?;
            (f, p)
        } else {
            let f = leer_entero_de_nodo(&nodo.hijos[0], lec)?;
            let p = leer_entero_de_nodo(&nodo.hijos[1], lec)?;
            (f, p)
        };

    let mut mapa = Mapping::new();
    mapa.insert(Value::String("fileID".to_string()), numero_i64(path_id));
    if file_id == 0 {
        return Ok(Value::Mapping(mapa));
    }
    if file_id < 0 {
        return Err(format!("PPtr con m_FileID negativo: {}", file_id));
    }
    let indice = (file_id - 1) as usize;
    let ext = ctx.externos.get(indice).ok_or_else(|| {
        format!(
            "PPtr con m_FileID {} fuera de rango (hay {} externos)",
            file_id,
            ctx.externos.len()
        )
    })?;
    mapa.insert(
        Value::String("guid".to_string()),
        Value::String(ext.guid.clone()),
    );
    mapa.insert(
        Value::String("type".to_string()),
        numero_i64(ext.tipo as i64),
    );
    Ok(Value::Mapping(mapa))
}

fn consumo_minimo(n: &Nodo) -> usize {
    if let Some(sz) = tamano_primitivo(&n.tipo) {
        return sz;
    }
    match n.tipo.as_str() {
        "string" | "vector" | "map" | "Array" | "TypelessData" => return 4,
        _ => {}
    }
    if es_pptr(n) {
        return 8;
    }
    if n.hijos.is_empty() {
        if n.byte_size > 0 {
            n.byte_size as usize
        } else {
            0
        }
    } else {
        let mut total = 0usize;
        for h in &n.hijos {
            total = total.saturating_add(consumo_minimo(h));
        }
        total
    }
}

fn decodificar_array(
    nodo_arr: &Nodo,
    lec: &mut Lector,
    ctx: &Contexto,
    prof: usize,
) -> Result<Value, String> {
    if prof > PROF_MAX {
        return Err("anidamiento de datos demasiado profundo".to_string());
    }
    let data = nodo_arr
        .hijos
        .iter()
        .find(|h| h.nombre == "data")
        .or_else(|| nodo_arr.hijos.last())
        .ok_or_else(|| "nodo Array sin hijo data".to_string())?;
    let size_nodo = if nodo_arr.hijos.len() >= 2 {
        nodo_arr
            .hijos
            .iter()
            .find(|h| h.nombre == "size")
            .or_else(|| nodo_arr.hijos.first())
    } else {
        None
    };

    let count = lec.i32()?;
    if let Some(sn) = size_nodo {
        if (sn.meta_flags & 0x4000) != 0 {
            lec.alinear4();
        }
    }
    if count < 0 {
        return Err(format!("longitud de array negativa: {}", count));
    }
    let count_usize = count as usize;
    let min_el = consumo_minimo(data);
    let restantes = lec.restantes();
    if min_el == 0 {
        if count_usize > MAX_ARRAY_VACIO {
            return Err("array de elementos vacíos demasiado grande".to_string());
        }
    } else {
        let necesario = count_usize
            .checked_mul(min_el)
            .ok_or_else(|| "longitud de array desbordada".to_string())?;
        if necesario > restantes {
            return Err(format!(
                "longitud de array corrupta: {} elementos × {} bytes mínimo > {} bytes restantes",
                count_usize, min_el, restantes
            ));
        }
    }

    let mut elementos = Vec::with_capacity(count_usize.min(4096));
    for _ in 0..count_usize {
        let v = decodificar_campo(data, lec, ctx, prof + 1)?;
        elementos.push(v);
    }
    if (nodo_arr.meta_flags & 0x4000) != 0 {
        lec.alinear4();
    }
    Ok(Value::Sequence(elementos))
}

/// Entrada del registro SerializeReference: rid + tipo (clase/ns/asm) +
/// datos inline decodificados con el type tree del refType que casa.
/// rid < 0 o clase vacía: sin datos (referencia nula).
fn decodificar_referenciado(
    nodo: &Nodo,
    lec: &mut Lector,
    ctx: &Contexto,
    prof: usize,
) -> Result<Value, String> {
    let mut mapa = Mapping::new();
    let mut rid: i64 = -2;
    let mut clase = String::new();
    let mut namespace = String::new();
    let mut assembly = String::new();
    for h in &nodo.hijos {
        match h.nombre.as_str() {
            "rid" => {
                let v = decodificar_campo(h, lec, ctx, prof + 1)?;
                rid = match &v {
                    Value::Number(n) => n.as_i64().unwrap_or(-2),
                    _ => -2,
                };
                mapa.insert(Value::String(h.nombre.clone()), v);
            }
            "type" => {
                let v = decodificar_campo(h, lec, ctx, prof + 1)?;
                if let Value::Mapping(m) = &v {
                    let texto = |k: &str| match m.get(Value::String(k.to_string())) {
                        Some(Value::String(s)) => s.clone(),
                        _ => String::new(),
                    };
                    clase = texto("class");
                    namespace = texto("ns");
                    assembly = texto("asm");
                }
                mapa.insert(Value::String(h.nombre.clone()), v);
            }
            "data" => {
                // Los datos inline van tras rid+tipo; se decodifican abajo
                // cuando ya se conoce el tipo. Aquí solo se reserva el hueco
                // si no hay datos.
                if rid < 0 || clase.is_empty() {
                    mapa.insert(Value::String(h.nombre.clone()), Value::Null);
                } else {
                    let ref_tipo = ctx
                        .ref_tipos
                        .iter()
                        .find(|t| {
                            t.clase == clase && t.namespace == namespace && t.assembly == assembly
                        })
                        .ok_or_else(|| {
                            format!(
                                "SerializeReference sin refType para {clase} ({namespace}, {assembly})"
                            )
                        })?;
                    let mut datos = Mapping::new();
                    for campo in &ref_tipo.root.hijos {
                        let v = decodificar_campo(campo, lec, ctx, prof + 1).map_err(|e| {
                            format!("SerializeReference {clase}.{}: {e}", campo.nombre)
                        })?;
                        datos.insert(Value::String(campo.nombre.clone()), v);
                    }
                    mapa.insert(
                        Value::String(h.nombre.clone()),
                        Value::Mapping(datos),
                    );
                }
            }
            _ => {
                let v = decodificar_campo(h, lec, ctx, prof + 1)?;
                mapa.insert(Value::String(h.nombre.clone()), v);
            }
        }
    }
    Ok(Value::Mapping(mapa))
}

fn decodificar_campo(
    nodo: &Nodo,
    lec: &mut Lector,
    ctx: &Contexto,
    prof: usize,
) -> Result<Value, String> {
    if prof > PROF_MAX {
        return Err("anidamiento de datos demasiado profundo".to_string());
    }
    let valor = decodificar_base(nodo, lec, ctx, prof)?;
    let tipo = nodo.tipo.as_str();
    // string, vector/map y Array gestionan su propia alineación; en el resto
    // manda metaFlags & 0x4000 tras el campo.
    let alineacion_propia =
        tipo == "string"
            || tipo == "vector"
            || tipo == "staticvector"
            || tipo == "map"
            || tipo == "Array"
            || es_nodo_array(nodo);
    if !alineacion_propia && (nodo.meta_flags & 0x4000) != 0 {
        lec.alinear4();
    }
    Ok(valor)
}

fn decodificar_base(
    nodo: &Nodo,
    lec: &mut Lector,
    ctx: &Contexto,
    prof: usize,
) -> Result<Value, String> {
    if prof > PROF_MAX {
        return Err("anidamiento de datos demasiado profundo".to_string());
    }
    let tipo = nodo.tipo.as_str();

    if tamano_primitivo(tipo).is_some() {
        return decodificar_primitivo(tipo, lec);
    }

    if tipo == "string" {
        let n = lec.i32()?;
        if n < 0 {
            return Err("longitud de string negativa".to_string());
        }
        let n_usize = n as usize;
        if n_usize > lec.restantes() {
            return Err("string truncado".to_string());
        }
        let datos = lec.leer_bytes(n_usize)?;
        lec.alinear4();
        return Ok(Value::String(String::from_utf8_lossy(datos).into_owned()));
    }

    if tipo == "TypelessData" {
        let n = lec.i32()?;
        if n < 0 {
            return Err("longitud de TypelessData negativa".to_string());
        }
        let n_usize = n as usize;
        if n_usize > lec.restantes() {
            return Err("TypelessData truncado".to_string());
        }
        let datos = lec.leer_bytes(n_usize)?;
        if n_usize > MAX_TYPELESS_SECUENCIA {
            // Se descarta el contenido de blobs enormes (secuencia vacía) para
            // no agotar memoria; los bytes ya se validaron y consumieron.
            return Ok(Value::Sequence(Vec::new()));
        }
        let mut seq = Vec::with_capacity(n_usize.min(4096));
        for &b in datos {
            seq.push(numero_u64(b as u64));
        }
        return Ok(Value::Sequence(seq));
    }

    if es_pptr(nodo) {
        return decodificar_pptr(nodo, lec, ctx);
    }

    if tipo == "vector" || tipo == "staticvector" || tipo == "map" {
        let arr = buscar_hijo_array(nodo)
            .ok_or_else(|| format!("nodo '{}' sin hijo Array", tipo))?;
        return decodificar_array(arr, lec, ctx, prof);
    }

    if tipo == "Array" || es_nodo_array(nodo) {
        return decodificar_array(nodo, lec, ctx, prof);
    }

    if tipo == "ReferencedObject" {
        return decodificar_referenciado(nodo, lec, ctx, prof);
    }

    if !nodo.hijos.is_empty() {
        let mut mapa = Mapping::new();
        for h in &nodo.hijos {
            let v = decodificar_campo(h, lec, ctx, prof + 1)
                .map_err(|e| format!("{}.{}: {e}", nodo.nombre, h.nombre))?;
            mapa.insert(Value::String(h.nombre.clone()), v);
        }
        return Ok(Value::Mapping(mapa));
    }

    // Hoja desconocida: por byteSize.
    let bs = nodo.byte_size;
    if bs == 0 {
        return Ok(Value::Null);
    }
    match bs {
        1 => Ok(numero_i64(lec.u8()? as i8 as i64)),
        2 => Ok(numero_i64(lec.u16()? as i16 as i64)),
        4 => Ok(numero_i64(lec.i32()? as i64)),
        8 => Ok(numero_i64(lec.i64()?)),
        16 => {
            let d = lec.leer_bytes(16)?;
            let mut seq = Vec::with_capacity(16);
            for &b in d {
                seq.push(numero_u64(b as u64));
            }
            Ok(Value::Sequence(seq))
        }
        otro => Err(format!(
            "campo '{}' de tipo '{}' con tamaño {} no soportado",
            nodo.nombre, nodo.tipo, otro
        )),
    }
}

// ---------------------------------------------------------------------------
// Pruebas
// ---------------------------------------------------------------------------

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::documentos::{partir_documentos, DocumentoUnity};
    use serde_yaml::{Mapping, Value};

    const COMUN: u32 = 0x8000_0000;

    enum Cadena {
        Comun(u32),
        Texto(&'static str),
    }

    struct NodoPrueba {
        nivel: u8,
        tipo: Cadena,
        nombre: Cadena,
        byte_size: i32,
        meta_flags: i32,
    }

    fn np(
        nivel: u8,
        tipo: Cadena,
        nombre: Cadena,
        byte_size: i32,
        meta_flags: i32,
    ) -> NodoPrueba {
        NodoPrueba {
            nivel,
            tipo,
            nombre,
            byte_size,
            meta_flags,
        }
    }

    struct Escritor {
        datos: Vec<u8>,
        grande: bool,
    }

    impl Escritor {
        fn nuevo(grande: bool) -> Self {
            Escritor {
                datos: Vec::new(),
                grande,
            }
        }
        fn u8(&mut self, v: u8) {
            self.datos.push(v);
        }
        fn bytes(&mut self, b: &[u8]) {
            self.datos.extend_from_slice(b);
        }
        fn u16(&mut self, v: u16) {
            if self.grande {
                self.bytes(&v.to_be_bytes());
            } else {
                self.bytes(&v.to_le_bytes());
            }
        }
        fn i16(&mut self, v: i16) {
            if self.grande {
                self.bytes(&v.to_be_bytes());
            } else {
                self.bytes(&v.to_le_bytes());
            }
        }
        fn u32(&mut self, v: u32) {
            if self.grande {
                self.bytes(&v.to_be_bytes());
            } else {
                self.bytes(&v.to_le_bytes());
            }
        }
        fn i32(&mut self, v: i32) {
            if self.grande {
                self.bytes(&v.to_be_bytes());
            } else {
                self.bytes(&v.to_le_bytes());
            }
        }
        fn u64(&mut self, v: u64) {
            if self.grande {
                self.bytes(&v.to_be_bytes());
            } else {
                self.bytes(&v.to_le_bytes());
            }
        }
        fn i64(&mut self, v: i64) {
            if self.grande {
                self.bytes(&v.to_be_bytes());
            } else {
                self.bytes(&v.to_le_bytes());
            }
        }
        fn f32(&mut self, v: f32) {
            self.u32(v.to_bits());
        }
        fn cstr(&mut self, s: &str) {
            self.bytes(s.as_bytes());
            self.u8(0);
        }
        fn alinear4(&mut self) {
            while self.datos.len() % 4 != 0 {
                self.datos.push(0);
            }
        }
    }

    fn resolver_ref(c: &Cadena, sbuf: &mut Vec<u8>) -> u32 {
        match c {
            Cadena::Comun(off) => COMUN | *off,
            Cadena::Texto(s) => {
                let off = sbuf.len() as u32;
                sbuf.extend_from_slice(s.as_bytes());
                sbuf.push(0);
                off
            }
        }
    }

    fn escribir_blob(e: &mut Escritor, nodos: &[NodoPrueba], version: u32) {
        // Formato blob: nNodos, tamBufferCadenas, nodos, buffer.
        let mut sbuf: Vec<u8> = Vec::new();
        let mut refs: Vec<(u32, u32)> = Vec::new();
        for n in nodos {
            refs.push((
                resolver_ref(&n.tipo, &mut sbuf),
                resolver_ref(&n.nombre, &mut sbuf),
            ));
        }
        e.i32(nodos.len() as i32);
        e.i32(sbuf.len() as i32);
        for (n, (off_tipo, off_nombre)) in nodos.iter().zip(refs.iter()) {
            let off_tipo = *off_tipo;
            let off_nombre = *off_nombre;
            e.u16(0);
            e.u8(n.nivel);
            e.u8(0);
            e.u32(off_tipo);
            e.u32(off_nombre);
            e.i32(n.byte_size);
            e.i32(0);
            e.i32(n.meta_flags);
            if version >= 19 {
                e.u64(0);
            }
        }
        e.bytes(&sbuf);
    }

    fn escribir_tipo(e: &mut Escritor, version: u32, class_id: i32, nodos: &[NodoPrueba]) {
        e.i32(class_id);
        if version >= 16 {
            e.u8(0); // stripped
        }
        if version >= 17 {
            e.i16(-1); // scriptTypeIndex
        }
        // En fixtures no hay clase 114 ni scriptTypeIndex >= 0: no scriptId.
        if version >= 13 {
            e.bytes(&[0u8; 16]); // oldTypeHash
        }
        escribir_blob(e, nodos, version);
        if version >= 21 {
            e.i32(0); // dependencias de tipo
        }
    }

    fn armar(version: u32, mut metadata: Vec<u8>, data: Vec<u8>) -> Vec<u8> {
        while metadata.len() % 4 != 0 {
            metadata.push(0);
        }
        let cabecera_len = if version >= 22 { 48usize } else { 20usize };
        let data_offset = cabecera_len + metadata.len();
        let file_size = data_offset + data.len();
        let mut out = Vec::new();
        if version >= 22 {
            out.extend_from_slice(&0u32.to_be_bytes());
            out.extend_from_slice(&0u32.to_be_bytes());
            out.extend_from_slice(&version.to_be_bytes());
            out.extend_from_slice(&0u32.to_be_bytes());
            out.extend_from_slice(&(metadata.len() as i64).to_be_bytes());
            out.extend_from_slice(&(file_size as i64).to_be_bytes());
            out.extend_from_slice(&(data_offset as i64).to_be_bytes());
            out.push(0u8); // endian little
            out.extend_from_slice(&[0u8; 7]);
        } else {
            out.extend_from_slice(&(metadata.len() as u32).to_be_bytes());
            out.extend_from_slice(&(file_size as u32).to_be_bytes());
            out.extend_from_slice(&version.to_be_bytes());
            out.extend_from_slice(&(data_offset as u32).to_be_bytes());
            out.push(0u8); // endian little
            out.extend_from_slice(&[0u8; 3]);
        }
        out.extend_from_slice(&metadata);
        out.extend_from_slice(&data);
        out
    }

    fn fixture_v22() -> Vec<u8> {
        let version = 22u32;
        let nodos_go = vec![
            np(0, Cadena::Comun(172), Cadena::Comun(55), 0, 0), // GameObject
            np(1, Cadena::Comun(840), Cadena::Comun(427), 0, 0), // m_Name (string)
            np(1, Cadena::Comun(981), Cadena::Texto("m_Component"), 0, 0),
            np(2, Cadena::Comun(49), Cadena::Comun(49), 0, 0x4000), // Array
            np(3, Cadena::Comun(222), Cadena::Comun(795), 4, 0),    // size
            np(3, Cadena::Texto("ComponentPair"), Cadena::Comun(106), 0, 0), // data
            np(4, Cadena::Comun(548), Cadena::Texto("component"), 12, 0),
            np(5, Cadena::Comun(222), Cadena::Texto("m_FileID"), 4, 0),
            np(5, Cadena::Comun(814), Cadena::Texto("m_PathID"), 8, 0),
            np(1, Cadena::Comun(581), Cadena::Texto("m_Material"), 12, 0),
            np(2, Cadena::Comun(222), Cadena::Texto("m_FileID"), 4, 0),
            np(2, Cadena::Comun(814), Cadena::Texto("m_PathID"), 8, 0),
        ];
        let nodos_tr = vec![
            np(0, Cadena::Comun(884), Cadena::Comun(55), 0, 0), // Transform
            np(1, Cadena::Comun(997), Cadena::Texto("m_LocalPosition"), 12, 0),
            np(2, Cadena::Comun(161), Cadena::Texto("x"), 4, 0),
            np(2, Cadena::Comun(161), Cadena::Texto("y"), 4, 0),
            np(2, Cadena::Comun(161), Cadena::Texto("z"), 4, 0),
        ];

        let mut datos_go = Escritor::nuevo(false);
        datos_go.i32(5);
        datos_go.bytes(b"Coche");
        datos_go.alinear4(); // padding del string (4+5=9 -> 12)
        datos_go.i32(1); // count de m_Component
        datos_go.i32(0); // m_FileID local
        datos_go.i64(1002); // m_PathID local
        datos_go.alinear4();
        datos_go.i32(1); // m_Material PPtr externo
        datos_go.i64(555);
        let payload_go = datos_go.datos;

        let mut datos_tr = Escritor::nuevo(false);
        datos_tr.f32(1.0);
        datos_tr.f32(2.0);
        datos_tr.f32(3.0);
        let payload_tr = datos_tr.datos;

        let byte_start_go = 0u64;
        let byte_start_tr = payload_go.len() as u64;
        let mut data = Vec::new();
        data.extend_from_slice(&payload_go);
        data.extend_from_slice(&payload_tr);

        let mut meta = Escritor::nuevo(false);
        meta.cstr("2022.3.0f1");
        meta.i32(5); // targetPlatform
        meta.u8(1); // enableTypeTree
        meta.i32(2); // typeCount
        escribir_tipo(&mut meta, version, 1, &nodos_go);
        escribir_tipo(&mut meta, version, 4, &nodos_tr);

        meta.i32(2); // objectCount
        meta.alinear4();
        meta.i64(1001);
        meta.i64(byte_start_go as i64);
        meta.u32(payload_go.len() as u32);
        meta.i32(0); // typeId -> GameObject
        meta.alinear4();
        meta.i64(1002);
        meta.i64(byte_start_tr as i64);
        meta.u32(payload_tr.len() as u32);
        meta.i32(1); // typeId -> Transform

        meta.i32(0); // scriptTypes

        meta.i32(1); // externals
        meta.cstr(""); // cstr vacío (v>=6)
        let guid_canon: [u8; 16] = [
            0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab,
            0xcd, 0xef,
        ];
        let mut guid_almacen = [0u8; 16];
        for (i, &b) in guid_canon.iter().enumerate() {
            guid_almacen[i] = (b >> 4) | (b << 4);
        }
        meta.bytes(&guid_almacen);
        meta.i32(3); // type externo
        meta.cstr("Assets/Materiales/Prueba.mat");

        meta.i32(0); // refTypes (v22)
        meta.cstr(""); // userInformation

        armar(version, meta.datos, data)
    }

    fn fixture_v15() -> Vec<u8> {
        let version = 15u32;
        let nodos_mat = vec![
            np(0, Cadena::Texto("Material"), Cadena::Comun(55), 0, 0),
            np(1, Cadena::Texto("PPtr<Shader>"), Cadena::Texto("m_Shader"), 12, 0),
            np(2, Cadena::Comun(222), Cadena::Texto("m_FileID"), 4, 0),
            np(2, Cadena::Comun(814), Cadena::Texto("m_PathID"), 8, 0),
            np(
                1,
                Cadena::Texto("SavedProperties"),
                Cadena::Texto("m_SavedProperties"),
                0,
                0,
            ),
            np(2, Cadena::Comun(241), Cadena::Texto("m_Floats"), 0, 0),
            np(3, Cadena::Comun(49), Cadena::Comun(49), 0, 0),
            np(4, Cadena::Comun(222), Cadena::Comun(795), 4, 0),
            np(4, Cadena::Comun(543), Cadena::Comun(106), 0, 0),
            np(5, Cadena::Comun(840), Cadena::Comun(155), 0, 0),
            np(5, Cadena::Comun(161), Cadena::Comun(778), 4, 0),
        ];

        let mut datos = Escritor::nuevo(false);
        datos.i32(1); // m_Shader: externo índice 1
        datos.i64(46);
        datos.i32(1); // map m_Floats: count 1
        datos.i32(6); // string "simple"
        datos.bytes(b"simple");
        datos.alinear4();
        datos.f32(0.5);
        datos.alinear4();
        let payload = datos.datos;

        let mut meta = Escritor::nuevo(false);
        meta.cstr("5.6.0f1");
        meta.i32(19); // targetPlatform
        meta.u8(1); // enableTypeTree
        meta.i32(1); // typeCount
        escribir_tipo(&mut meta, version, 21, &nodos_mat);

        meta.i32(1); // objectCount
        meta.alinear4();
        meta.i64(2100000); // pathId
        meta.u32(0); // byteStart (v<22)
        meta.u32(payload.len() as u32); // byteSize
        meta.i32(21); // typeId = classId (v<16)
        meta.i16(21); // classId i16 extra
        meta.i16(0); // isDestroyed (v<=16)
        meta.u8(0); // stripped (15<=v<17)

        meta.i32(0); // scriptTypes (v>=11)

        meta.i32(1); // externals
        meta.cstr(""); // cstr vacío (v>=6)
        let mut guid_canon = [0u8; 16];
        guid_canon[8] = 0xf0; // builtin extra: 0000000000000000f000000000000000
        let mut guid_almacen = [0u8; 16];
        for (i, &b) in guid_canon.iter().enumerate() {
            guid_almacen[i] = (b >> 4) | (b << 4);
        }
        meta.bytes(&guid_almacen);
        meta.i32(3); // type externo
        meta.cstr("Library/unity default resources");

        meta.cstr(""); // userInformation (v>=5)

        armar(version, meta.datos, payload)
    }

    fn campo<'a>(doc: &'a DocumentoUnity, clave: &str) -> Option<&'a Value> {
        match &doc.valor {
            Value::Mapping(m) => m.get(&Value::String(clave.to_string())),
            _ => None,
        }
    }

    #[test]
    fn v22_prefab_minimo() {
        let bytes = fixture_v22();
        assert!(es_serialized_file(&bytes));
        let docs = documentos_binarios(&bytes).expect("decodifica v22");
        assert_eq!(docs.len(), 2);

        let go = &docs[0];
        assert_eq!(go.clase, 1);
        assert_eq!(go.file_id, 1001);
        assert_eq!(go.nombre, "GameObject");
        assert!(!go.stripped);

        let esperado_nombre = Value::String("Coche".to_string());
        assert_eq!(campo(go, "m_Name"), Some(&esperado_nombre));

        let mut ref_local = Mapping::new();
        ref_local.insert(Value::String("fileID".to_string()), numero_i64(1002));
        let mut elemento = Mapping::new();
        elemento.insert(
            Value::String("component".to_string()),
            Value::Mapping(ref_local),
        );
        let esperado_comp = Value::Sequence(vec![Value::Mapping(elemento)]);
        assert_eq!(campo(go, "m_Component"), Some(&esperado_comp));

        let mut ext = Mapping::new();
        ext.insert(Value::String("fileID".to_string()), numero_i64(555));
        ext.insert(
            Value::String("guid".to_string()),
            Value::String("0123456789abcdef0123456789abcdef".to_string()),
        );
        ext.insert(Value::String("type".to_string()), numero_i64(3));
        let esperado_mat = Value::Mapping(ext);
        assert_eq!(campo(go, "m_Material"), Some(&esperado_mat));

        let tr = &docs[1];
        assert_eq!(tr.clase, 4);
        assert_eq!(tr.file_id, 1002);
        assert_eq!(tr.nombre, "Transform");

        let lp = campo(tr, "m_LocalPosition").expect("m_LocalPosition");
        match lp {
            Value::Mapping(m) => {
                let ex = numero_flotante(1.0);
                let ey = numero_flotante(2.0);
                let ez = numero_flotante(3.0);
                assert_eq!(m.get(&Value::String("x".to_string())), Some(&ex));
                assert_eq!(m.get(&Value::String("y".to_string())), Some(&ey));
                assert_eq!(m.get(&Value::String("z".to_string())), Some(&ez));
            }
            _ => panic!("m_LocalPosition no es un mapa"),
        }
    }

    #[test]
    fn v15_material_minimo() {
        let bytes = fixture_v15();
        assert!(es_serialized_file(&bytes));
        let docs = documentos_binarios(&bytes).expect("decodifica v15");
        assert_eq!(docs.len(), 1);
        let mat = &docs[0];
        assert_eq!(mat.clase, 21);
        assert_eq!(mat.file_id, 2100000);
        assert_eq!(mat.nombre, "Material");
        assert!(!mat.stripped);

        let mut shader = Mapping::new();
        shader.insert(Value::String("fileID".to_string()), numero_i64(46));
        shader.insert(
            Value::String("guid".to_string()),
            Value::String("0000000000000000f000000000000000".to_string()),
        );
        shader.insert(Value::String("type".to_string()), numero_i64(3));
        let esperado_shader = Value::Mapping(shader);
        assert_eq!(campo(mat, "m_Shader"), Some(&esperado_shader));

        let saved = campo(mat, "m_SavedProperties").expect("m_SavedProperties");
        let floats = match saved {
            Value::Mapping(m) => m.get(&Value::String("m_Floats".to_string())),
            _ => None,
        }
        .expect("m_Floats");
        let mut par = Mapping::new();
        par.insert(
            Value::String("first".to_string()),
            Value::String("simple".to_string()),
        );
        par.insert(
            Value::String("second".to_string()),
            numero_flotante(0.5),
        );
        let esperado = Value::Sequence(vec![Value::Mapping(par)]);
        assert_eq!(floats, &esperado);
    }

    #[test]
    fn cabecera_corrupta_y_version_no_soportada() {
        let mut v23 = vec![0u8; 20];
        v23[8..12].copy_from_slice(&23u32.to_be_bytes());
        assert!(!es_serialized_file(&v23));
        let err = documentos_binarios(&v23).expect_err("version 23 debe fallar");
        assert!(err.contains("versión"), "error inesperado: {}", err);

        assert!(documentos_binarios(&[0u8; 8]).is_err());

        let mut v22_corto = vec![0u8; 24];
        v22_corto[8..12].copy_from_slice(&22u32.to_be_bytes());
        assert!(documentos_binarios(&v22_corto).is_err());

        let mut valido = fixture_v22();
        let _ = es_serialized_file(&valido);
        valido.truncate(valido.len().saturating_sub(5));
        let _ = documentos_binarios(&valido);

        let basura: Vec<u8> = (0..200u16).map(|i| (i * 37 % 251) as u8).collect();
        assert!(!es_serialized_file(&basura));
        let _ = documentos_binarios(&basura);
    }

    #[test]
    fn paridad_yaml_binario_prefab_minimo() {
        let yaml = "%YAML 1.1\n%TAG !u! tag:unity3d.com,2011:\n--- !u!1 &1001\nGameObject:\n  m_Name: Coche\n  m_Component:\n  - component: {fileID: 1002}\n  m_Material: {fileID: 555, guid: 0123456789abcdef0123456789abcdef, type: 3}\n";
        let docs_yaml = partir_documentos(yaml);
        let docs_bin = documentos_binarios(&fixture_v22()).expect("binario v22");
        assert_eq!(docs_yaml.len(), 1);
        assert!(!docs_bin.is_empty());
        let y = &docs_yaml[0];
        let b = &docs_bin[0];
        assert_eq!(y.clase, b.clase);
        assert_eq!(y.file_id, b.file_id);
        assert_eq!(y.nombre, b.nombre);
        assert_eq!(y.stripped, b.stripped);
        assert_eq!(campo(y, "m_Name"), campo(b, "m_Name"));
        assert_eq!(campo(y, "m_Component"), campo(b, "m_Component"));
        assert_eq!(campo(y, "m_Material"), campo(b, "m_Material"));
    }
}
