//! Búsqueda en el índice.
//!
//! No se usa el QueryParser de tantivy: la consulta pasa por el mismo
//! tokenizador que el texto, así que `-KM3`, `X1:15` o `=A1+P2-KM3` nunca se
//! interpretan como exclusión, campo u operador.
//!
//! Cada palabra de la consulta se busca también con sus sinónimos y, si no
//! sale en ningún plano, con la palabra más parecida que sí sale (erratas).
//! Las notas de las fichas que coinciden van antes que las páginas, y
//! detrás de ellas unas pocas páginas de los documentos de funcionamiento
//! (`lectura/`), que solo se encuentran por los elementos buscados.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::IsTerminal;
use std::path::Path;

use anyhow::{Context, Result, bail};
use tantivy::collector::{DocSetCollector, TopDocs};
use tantivy::query::{
    BooleanQuery, BoostQuery, ConstScoreQuery, Occur, PhraseQuery, Query, TermQuery,
};
use tantivy::schema::{Field, IndexRecordOption, Value};
use tantivy::snippet::SnippetGenerator;
use tantivy::{DocId, Index, Score, Searcher, SegmentReader, TantivyDocument, Term};

use crate::cruzadas::Marca;
use crate::erratas;
use crate::index::{self, CLASE_FICHA, CLASE_LECTURA, CLASE_NOTA, CLASE_PAGINA, Campos};
use crate::sinonimos::Sinonimos;
use crate::tipos::Tipo;
use crate::tokens;

/// Peso extra cuando los términos aparecen juntos y en orden.
const PESO_FRASE: f32 = 3.0;
/// Extra cuando un término está en el título de la hoja, en veces su idf.
/// BM25 da como mucho idf × (k1 + 1) = idf × 2,2 por un término en el texto:
/// con 3, estar en el título pesa más que repetirse mucho en el texto.
const PESO_TITULO: f32 = 3.0;
/// Las hojas de lista o índice puntúan esto por su nota (salen detrás).
const FACTOR_LISTA: f32 = 0.25;
/// Peso de que otras hojas lleven a esta con una referencia cruzada de lo
/// buscado (la bobina de -KM1, a la que apuntan todos sus contactos). Alto:
/// al buscar una referencia, su hoja principal va antes que las que solo la
/// nombran o la llevan en el título. BM25 satura con las repeticiones
/// (1 página: 0,45; 2: 0,62; 6: 0,83, por el idf), así que hace falta.
const PESO_APUNTADA: f32 = 8.0;
const MAX_FRAGMENTO: usize = 160;
/// Tarjetas de funcionamiento como mucho por búsqueda: no tapan los esquemas.
pub const MAX_LECTURA: usize = 3;

/// Trozo del fragmento de contexto; `resaltado` si es lo que se buscó.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Trozo {
    pub texto: String,
    pub resaltado: bool,
}

#[derive(Debug, serde::Serialize)]
pub struct Resultado {
    pub maquina: String,
    /// Archivo del PDF, o `ficha.md` en las notas.
    pub archivo: String,
    /// Página del PDF, o número de la nota en la ficha.
    pub pagina: u64,
    /// Número de hoja del cajetín, si se ha leído.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hoja: Option<u64>,
    /// Referencias cruzadas de esta página de lo buscado (`I:5.2` -> hoja 127).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub saltos: Vec<Marca>,
    /// Nota de la ficha de la máquina (avería conocida, aviso...).
    pub nota: bool,
    /// Página de un documento de funcionamiento (`lectura/`).
    pub lectura: bool,
    /// Título de la hoja según el cajetín, o sección de la nota, si lo hay.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub titulo: Option<String>,
    /// Tipo del PDF (`eléctrico`...), si se sabe.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tipo: Option<&'static str>,
    /// Página escaneada leída con OCR: el texto puede tener errores.
    pub ocr: bool,
    pub puntuacion: f32,
    /// Fragmento de contexto en trozos.
    pub fragmento: Vec<Trozo>,
    /// Palabras de esta página que se han encontrado en lugar de las
    /// escritas (sinónimos o erratas corregidas), para resaltarlas.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub equivalentes: Vec<String>,
}

/// Palabra escrita que no sale en ningún plano y la que se ha buscado.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Correccion {
    pub escrita: String,
    pub buscada: String,
}

#[derive(Debug)]
pub struct Busqueda {
    pub resultados: Vec<Resultado>,
    pub correcciones: Vec<Correccion>,
}

/// Cómo buscar.
pub struct Opciones<'a> {
    /// Solo esta máquina: nombre exacto de la carpeta (`resolver_maquina`).
    pub maquina: Option<&'a str>,
    /// Solo PDFs de este tipo (las notas de las fichas salen igual).
    pub tipo: Option<Tipo>,
    pub sinonimos: &'a Sinonimos,
    /// Corregir palabras que no salen en ningún plano.
    pub erratas: bool,
    pub limite: usize,
}

/// Máquina del índice con los alias de su ficha.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Maquina {
    pub carpeta: String,
    pub alias: Vec<String>,
    /// Documentos de funcionamiento (`lectura/`) que tiene.
    pub lectura: usize,
}

/// Documento de funcionamiento de una máquina.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct DocLectura {
    pub archivo: String,
    pub paginas: u64,
}

pub fn abrir(dir_indice: &Path) -> Result<Index> {
    let indice = Index::open_in_dir(dir_indice).with_context(|| {
        format!(
            "no hay índice en {}; ejecuta primero `archivman index`",
            dir_indice.display()
        )
    })?;
    tokens::registrar(&indice);
    if indice.schema() != index::esquema().0 {
        bail!(
            "el índice de {} es de una versión anterior de archivman; \
             vuelve a ejecutar `archivman index`",
            dir_indice.display()
        );
    }
    Ok(indice)
}

/// Términos de un campo STRING en todo el índice, ordenados.
fn terminos_de_campo(buscador: &Searcher, campo: Field) -> Result<BTreeSet<String>> {
    let mut nombres = BTreeSet::new();
    for segmento in buscador.segment_readers() {
        let invertido = segmento.inverted_index(campo)?;
        let mut terminos = invertido.terms().stream()?;
        while terminos.advance() {
            nombres.insert(String::from_utf8_lossy(terminos.key()).into_owned());
        }
    }
    Ok(nombres)
}

/// Máquinas (carpetas) que hay en el índice, ordenadas.
pub fn maquinas(dir_indice: &Path) -> Result<Vec<String>> {
    let indice = abrir(dir_indice)?;
    let (_, campos) = index::esquema();
    let buscador = indice.reader()?.searcher();
    Ok(terminos_de_campo(&buscador, campos.carpeta)?
        .into_iter()
        .collect())
}

/// Marcas de referencia cruzada de una página, para el lector.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct PaginaCruzadas {
    pub pagina: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hoja: Option<u64>,
    pub marcas: Vec<Marca>,
}

/// Páginas de un PDF con número de hoja o marcas, en orden.
pub fn cruzadas_pdf(
    dir_indice: &Path,
    carpeta: &str,
    archivo: &str,
) -> Result<Vec<PaginaCruzadas>> {
    let indice = abrir(dir_indice)?;
    let (_, campos) = index::esquema();
    let buscador = indice.reader()?.searcher();
    let q = BooleanQuery::new(vec![
        filtro(campos.clase, CLASE_PAGINA),
        filtro(campos.carpeta, carpeta),
        filtro(campos.archivo, archivo),
    ]);
    let mut paginas = Vec::new();
    for direccion in buscador.search(&q, &DocSetCollector)? {
        let doc: TantivyDocument = buscador.doc(direccion)?;
        let p = PaginaCruzadas {
            pagina: u64_de(&doc, campos.pagina).unwrap_or_default(),
            hoja: u64_de(&doc, campos.hoja),
            marcas: marcas_de(&doc, &campos),
        };
        if p.hoja.is_some() || !p.marcas.is_empty() {
            paginas.push(p);
        }
    }
    paginas.sort_by_key(|p| p.pagina);
    Ok(paginas)
}

/// Máquinas con sus alias (de `ficha.md`), ordenadas por carpeta.
pub fn maquinas_con_alias(dir_indice: &Path) -> Result<Vec<Maquina>> {
    let indice = abrir(dir_indice)?;
    let (_, campos) = index::esquema();
    let buscador = indice.reader()?.searcher();
    let mut alias: HashMap<String, Vec<String>> = HashMap::new();
    let fichas = TermQuery::new(
        Term::from_field_text(campos.clase, CLASE_FICHA),
        IndexRecordOption::Basic,
    );
    for direccion in buscador.search(&fichas, &DocSetCollector)? {
        let doc: TantivyDocument = buscador.doc(direccion)?;
        let carpeta = texto_de(&doc, campos.carpeta);
        let lista = doc
            .get_all(campos.alias)
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect();
        alias.insert(carpeta, lista);
    }
    let mut lectura: HashMap<String, BTreeSet<String>> = HashMap::new();
    for direccion in buscador.search(&lectura_de(&campos, None), &DocSetCollector)? {
        let doc: TantivyDocument = buscador.doc(direccion)?;
        lectura
            .entry(texto_de(&doc, campos.carpeta))
            .or_default()
            .insert(texto_de(&doc, campos.archivo));
    }
    Ok(terminos_de_campo(&buscador, campos.carpeta)?
        .into_iter()
        .map(|carpeta| Maquina {
            alias: alias.remove(&carpeta).unwrap_or_default(),
            lectura: lectura.get(&carpeta).map_or(0, BTreeSet::len),
            carpeta,
        })
        .collect())
}

/// Páginas de documentos de funcionamiento, de una máquina o de todas.
fn lectura_de(campos: &Campos, carpeta: Option<&str>) -> BooleanQuery {
    let mut q = vec![filtro(campos.clase, CLASE_LECTURA)];
    if let Some(c) = carpeta {
        q.push(filtro(campos.carpeta, c));
    }
    BooleanQuery::new(q)
}

/// Documentos de funcionamiento de una máquina (nombre exacto de la
/// carpeta), por archivo, con su número de páginas.
pub fn documentos_lectura(dir_indice: &Path, carpeta: &str) -> Result<Vec<DocLectura>> {
    let indice = abrir(dir_indice)?;
    let (_, campos) = index::esquema();
    let buscador = indice.reader()?.searcher();
    let mut paginas: BTreeMap<String, u64> = BTreeMap::new();
    for direccion in buscador.search(&lectura_de(&campos, Some(carpeta)), &DocSetCollector)? {
        let doc: TantivyDocument = buscador.doc(direccion)?;
        let n = u64_de(&doc, campos.pagina).unwrap_or_default();
        let max = paginas.entry(texto_de(&doc, campos.archivo)).or_default();
        *max = (*max).max(n);
    }
    Ok(paginas
        .into_iter()
        .map(|(archivo, paginas)| DocLectura { archivo, paginas })
        .collect())
}

/// Tipos de PDF que hay en el índice.
pub fn tipos(dir_indice: &Path) -> Result<Vec<Tipo>> {
    let indice = abrir(dir_indice)?;
    let (_, campos) = index::esquema();
    let buscador = indice.reader()?.searcher();
    let mut tipos: Vec<Tipo> = terminos_de_campo(&buscador, campos.tipo)?
        .iter()
        .filter_map(|c| Tipo::de_clave(c))
        .collect();
    tipos.sort();
    Ok(tipos)
}

/// Carpeta de la máquina que el usuario escribe (`prensa 15`, `Prensa-15`,
/// o un alias de la ficha como `P15`). Sin distinguir mayúsculas, acentos,
/// espacios ni guiones.
pub fn resolver_maquina(dir_indice: &Path, nombre: &str) -> Result<String> {
    let todas = maquinas_con_alias(dir_indice)?;
    let clave = tokens::clave_maquina(nombre);
    let coinciden: Vec<&str> = todas
        .iter()
        .filter(|m| {
            std::iter::once(&m.carpeta)
                .chain(&m.alias)
                .any(|n| tokens::clave_maquina(n) == clave)
        })
        .map(|m| m.carpeta.as_str())
        .collect();
    match coinciden.as_slice() {
        [una] => Ok((*una).to_string()),
        [] => bail!(
            "no hay ninguna máquina «{nombre}». Máquinas: {}",
            todas
                .iter()
                .map(|m| m.carpeta.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
        varias => bail!(
            "«{nombre}» puede ser {}; escribe el nombre exacto de la carpeta",
            varias.join(" o ")
        ),
    }
}

/// Tipo escrito por el usuario (`hidráulico`, `hydraulique`, `elec`...).
pub fn resolver_tipo(texto: &str) -> Result<Tipo> {
    Tipo::interpretar(texto).with_context(|| {
        format!("no conozco el tipo «{texto}»: eléctrico, hidráulico, neumático o manual")
    })
}

/// Nota fija por estar en el título: `PESO_TITULO` veces el idf del término
/// en el texto. No depende de lo largo que sea el título ni de cuántas hojas
/// tengan título (BM25 sobre un campo casi vacío lo hundiría).
fn extra_titulo(buscador: &Searcher, campos: &Campos, t: &str) -> Result<Score> {
    let n = buscador.num_docs() as f32;
    let df = buscador.doc_freq(&Term::from_field_text(campos.texto, t))? as f32;
    let idf = (1.0 + (n - df + 0.5) / (df + 0.5)).ln();
    Ok(PESO_TITULO * idf)
}

fn termino(campo: Field, t: &str) -> Box<dyn Query> {
    Box::new(TermQuery::new(
        Term::from_field_text(campo, t),
        IndexRecordOption::WithFreqs,
    ))
}

/// Obligatorio pero sin sumar nota.
fn filtro(campo: Field, valor: &str) -> (Occur, Box<dyn Query>) {
    let q = TermQuery::new(
        Term::from_field_text(campo, valor),
        IndexRecordOption::Basic,
    );
    (
        Occur::Must,
        Box::new(ConstScoreQuery::new(Box::new(q), 0.0)),
    )
}

/// Construye la consulta. `grupos`: por cada palabra de la consulta, los
/// términos que valen (el primero es el principal; los demás, sinónimos).
/// Todos los grupos son obligatorios (en el texto, en el título o en el
/// nombre de la máquina), con un extra si están en el título y otro si los
/// principales aparecen como frase. Con `en_texto`, alguno tiene que estar
/// en el texto o el título (no basta el nombre de la máquina).
fn construir_consulta(
    buscador: &Searcher,
    campos: &Campos,
    grupos: &[Vec<String>],
    filtros: Vec<(Occur, Box<dyn Query>)>,
    en_texto: bool,
) -> Result<Box<dyn Query>> {
    let mut partes: Vec<(Occur, Box<dyn Query>)> = Vec::new();
    for grupo in grupos {
        let mut alguno: Vec<Box<dyn Query>> = Vec::new();
        for t in grupo {
            alguno.push(termino(campos.texto, t));
            alguno.push(termino(campos.maquina, t));
            alguno.push(Box::new(ConstScoreQuery::new(
                termino(campos.titulo, t),
                extra_titulo(buscador, campos, t)?,
            )));
        }
        partes.push((Occur::Must, Box::new(BooleanQuery::union(alguno))));
        partes.push((
            Occur::Should,
            Box::new(BoostQuery::new(
                termino(campos.apuntada, &grupo[0]),
                PESO_APUNTADA,
            )),
        ));
    }
    if grupos.len() >= 2 {
        for campo in [campos.texto, campos.maquina] {
            let frase = PhraseQuery::new(
                grupos
                    .iter()
                    .map(|g| Term::from_field_text(campo, &g[0]))
                    .collect(),
            );
            partes.push((
                Occur::Should,
                Box::new(BoostQuery::new(Box::new(frase), PESO_FRASE)),
            ));
        }
    }
    if en_texto {
        let en_texto: Vec<Box<dyn Query>> = grupos
            .iter()
            .flatten()
            .flat_map(|t| [termino(campos.texto, t), termino(campos.titulo, t)])
            .collect();
        partes.push((
            Occur::Must,
            Box::new(ConstScoreQuery::new(
                Box::new(BooleanQuery::union(en_texto)),
                0.0,
            )),
        ));
    }
    partes.extend(filtros);
    Ok(Box::new(BooleanQuery::new(partes)))
}

/// Consulta de los documentos de funcionamiento: solo cuentan los elementos
/// (`Y12`, `-KM3`; ver `tokens::es_elemento`), que tienen que salir todos en
/// la página. Las demás palabras de la consulta valen si nombran una máquina
/// (`prensa 15 Y12`) y se ignoran si no (`Y12 bobina`). Sin elementos, None.
fn consulta_lectura(
    buscador: &Searcher,
    campos: &Campos,
    grupos: &[Vec<String>],
    filtros: Vec<(Occur, Box<dyn Query>)>,
) -> Result<Option<Box<dyn Query>>> {
    let mut partes: Vec<(Occur, Box<dyn Query>)> = Vec::new();
    let mut elementos = 0;
    for grupo in grupos {
        if tokens::es_elemento(&grupo[0]) {
            elementos += 1;
            let alguno = grupo.iter().map(|t| termino(campos.lectura, t)).collect();
            partes.push((Occur::Must, Box::new(BooleanQuery::union(alguno))));
            continue;
        }
        let mut de_maquina: Vec<Box<dyn Query>> = Vec::new();
        for t in grupo {
            if buscador.doc_freq(&Term::from_field_text(campos.maquina, t))? > 0 {
                de_maquina.push(termino(campos.maquina, t));
            }
        }
        if !de_maquina.is_empty() {
            partes.push((
                Occur::Must,
                Box::new(ConstScoreQuery::new(
                    Box::new(BooleanQuery::union(de_maquina)),
                    0.0,
                )),
            ));
        }
    }
    if elementos == 0 {
        return Ok(None);
    }
    partes.extend(filtros);
    Ok(Some(Box::new(BooleanQuery::new(partes))))
}

/// ¿Sale el término en algún documento (texto, título o máquina)?
fn existe(buscador: &Searcher, campos: &Campos, t: &str) -> Result<bool> {
    for campo in [campos.texto, campos.titulo, campos.maquina] {
        if buscador.doc_freq(&Term::from_field_text(campo, t))? > 0 {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Palabras de letras del índice y en cuántos documentos salen, para
/// corregir erratas.
fn diccionario(buscador: &Searcher, campos: &Campos) -> Result<HashMap<String, u64>> {
    let mut palabras: HashMap<String, u64> = HashMap::new();
    for segmento in buscador.segment_readers() {
        for campo in [campos.texto, campos.titulo, campos.maquina] {
            let invertido = segmento.inverted_index(campo)?;
            let mut terminos = invertido.terms().stream()?;
            while terminos.advance() {
                let Ok(t) = std::str::from_utf8(terminos.key()) else {
                    continue;
                };
                if crate::sinonimos::es_palabra(t) {
                    *palabras.entry(t.to_string()).or_default() +=
                        u64::from(terminos.value().doc_freq);
                }
            }
        }
    }
    Ok(palabras)
}

/// Términos de cada palabra de la consulta: ella misma o su corrección,
/// y sus sinónimos.
fn grupos_de(
    buscador: &Searcher,
    campos: &Campos,
    terminos: &[String],
    op: &Opciones,
) -> Result<(Vec<Vec<String>>, Vec<Correccion>)> {
    let mut grupos = Vec::new();
    let mut correcciones = Vec::new();
    let mut dicc: Option<HashMap<String, u64>> = None;
    for t in terminos {
        let con_sinonimos = |t: &str| {
            let mut g = vec![t.to_string()];
            g.extend(op.sinonimos.de(t).iter().cloned());
            g
        };
        let grupo = con_sinonimos(t);
        let mut alguno_existe = false;
        for g in &grupo {
            if existe(buscador, campos, g)? {
                alguno_existe = true;
                break;
            }
        }
        if !alguno_existe && op.erratas && erratas::errores_admitidos(t.chars().count()) > 0 {
            if dicc.is_none() {
                dicc = Some(diccionario(buscador, campos)?);
            }
            let candidatas = dicc.iter().flatten().map(|(p, n)| (p.as_str(), *n));
            if let Some(buena) = erratas::corregir(t, candidatas) {
                correcciones.push(Correccion {
                    escrita: t.clone(),
                    buscada: buena.clone(),
                });
                grupos.push(con_sinonimos(&buena));
                continue;
            }
        }
        grupos.push(grupo);
    }
    Ok((grupos, correcciones))
}

fn texto_de(doc: &TantivyDocument, campo: Field) -> String {
    doc.get_first(campo)
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string()
}

/// Busca en todas las máquinas, sin sinónimos ni erratas.
pub fn buscar(dir_indice: &Path, consulta: &str, limite: usize) -> Result<Vec<Resultado>> {
    buscar_en(dir_indice, consulta, None, limite)
}

/// Busca solo en una máquina (`maquina` es el nombre exacto de la carpeta,
/// por ejemplo el que da `resolver_maquina`), o en todas si es None. Sin
/// sinónimos ni erratas.
pub fn buscar_en(
    dir_indice: &Path,
    consulta: &str,
    maquina: Option<&str>,
    limite: usize,
) -> Result<Vec<Resultado>> {
    let ninguno = Sinonimos::ninguno();
    let op = Opciones {
        maquina,
        tipo: None,
        sinonimos: &ninguno,
        erratas: false,
        limite,
    };
    Ok(buscar_con(dir_indice, consulta, &op)?.resultados)
}

/// Busca con todas las opciones: primero las notas de las fichas en cuyo
/// texto sale lo buscado, luego las páginas.
pub fn buscar_con(dir_indice: &Path, consulta: &str, op: &Opciones) -> Result<Busqueda> {
    let terminos = tokens::terminos_consulta(consulta);
    if terminos.is_empty() {
        bail!("la consulta {consulta:?} no tiene nada que buscar");
    }
    let indice = abrir(dir_indice)?;
    let (_, campos) = index::esquema();
    let lector = indice.reader()?;
    let buscador = lector.searcher();
    let (grupos, correcciones) = grupos_de(&buscador, &campos, &terminos, op)?;
    // Lo que se busca en lugar de lo escrito: se resalta si sale en la página
    let otros: BTreeSet<&str> = grupos
        .iter()
        .zip(&terminos)
        .flat_map(|(g, t)| g.iter().filter(move |x| *x != t))
        .map(String::as_str)
        .collect();
    // Todo lo que se busca: para elegir los saltos de cada página
    let buscados: BTreeSet<&str> = grupos.iter().flatten().map(String::as_str).collect();
    let marcar = Resaltar {
        otros: &otros,
        buscados: &buscados,
    };

    let filtros = |clase| {
        let mut f = vec![filtro(campos.clase, clase)];
        if let Some(m) = op.maquina {
            f.push(filtro(campos.carpeta, m));
        }
        f
    };

    // Notas de las fichas: solo si lo buscado sale en la propia nota
    let q_notas = construir_consulta(&buscador, &campos, &grupos, filtros(CLASE_NOTA), true)?;
    let notas = buscador.search(&*q_notas, &TopDocs::with_limit(op.limite).order_by_score())?;
    let mut resultados = recoger(&buscador, &campos, campos.texto, &*q_notas, notas, &marcar)?;

    // Documentos de funcionamiento: unos pocos, por los elementos buscados
    let quedan = op.limite.saturating_sub(resultados.len()).min(MAX_LECTURA);
    if quedan > 0
        && let Some(q) = consulta_lectura(&buscador, &campos, &grupos, filtros(CLASE_LECTURA))?
    {
        let lectura = buscador.search(&*q, &TopDocs::with_limit(quedan).order_by_score())?;
        resultados.extend(recoger(
            &buscador,
            &campos,
            campos.lectura,
            &*q,
            lectura,
            &marcar,
        )?);
    }

    let mut f_paginas = filtros(CLASE_PAGINA);
    if let Some(t) = op.tipo {
        f_paginas.push(filtro(campos.tipo, t.clave()));
    }
    let q_paginas = construir_consulta(&buscador, &campos, &grupos, f_paginas, false)?;
    let quedan = op.limite.saturating_sub(resultados.len());
    if quedan > 0 {
        // Las hojas de lista o índice puntúan menos: los esquemas salen antes.
        let recolector = TopDocs::with_limit(quedan).tweak_score(|segmento: &SegmentReader| {
            let lista = segmento
                .fast_fields()
                .u64(index::CAMPO_LISTA)
                .map(|c| c.first_or_default_col(0));
            move |doc: DocId, nota: Score| match &lista {
                Ok(col) if col.get_val(doc) == 1 => nota * FACTOR_LISTA,
                _ => nota,
            }
        });
        let paginas = buscador.search(&*q_paginas, &recolector)?;
        resultados.extend(recoger(
            &buscador,
            &campos,
            campos.texto,
            &*q_paginas,
            paginas,
            &marcar,
        )?);
    }
    Ok(Busqueda {
        resultados,
        correcciones,
    })
}

/// Qué se marca en cada resultado.
struct Resaltar<'a> {
    /// Términos buscados en lugar de los escritos (sinónimos, erratas).
    otros: &'a BTreeSet<&'a str>,
    /// Todos los términos buscados.
    buscados: &'a BTreeSet<&'a str>,
}

/// Marcas de referencia cruzada guardadas con una página.
fn marcas_de(doc: &TantivyDocument, campos: &Campos) -> Vec<Marca> {
    let json = texto_de(doc, campos.cruzadas);
    if json.is_empty() {
        return Vec::new();
    }
    serde_json::from_str(&json).unwrap_or_default()
}

/// Saltos de la página que hablan de lo buscado, sin repetir (la tabla de
/// contactos de una bobina repite hoja). Con las mismas reglas que la
/// búsqueda: `KM1` elige `-KM1`, `I:5` elige `I:5.2`.
fn saltos_de(marcas: Vec<Marca>, buscados: &BTreeSet<&str>) -> Vec<Marca> {
    let mut vistos = BTreeSet::new();
    marcas
        .into_iter()
        .filter(|m| {
            !m.referencia.is_empty()
                && tokens::tokens_indice(&m.referencia)
                    .iter()
                    .any(|t| buscados.contains(t.text.as_str()))
        })
        .filter(|m| vistos.insert((m.referencia.clone(), m.hoja, m.columna)))
        .collect()
}

fn u64_de(doc: &TantivyDocument, campo: Field) -> Option<u64> {
    doc.get_first(campo).and_then(|v| v.as_u64())
}

/// Convierte los documentos encontrados en resultados, de mayor a menor
/// nota (empates: por máquina, archivo y página). `campo_texto`: de dónde se
/// saca el fragmento (`texto`, o `lectura` en los documentos de funcionamiento).
fn recoger(
    buscador: &Searcher,
    campos: &Campos,
    campo_texto: Field,
    query: &dyn Query,
    mejores: Vec<(Score, tantivy::DocAddress)>,
    marcar: &Resaltar,
) -> Result<Vec<Resultado>> {
    let otros = marcar.otros;
    let mut generador = SnippetGenerator::create(buscador, query, campo_texto)?;
    generador.set_max_num_chars(MAX_FRAGMENTO);
    let mut resultados = Vec::with_capacity(mejores.len());
    for (puntuacion, direccion) in mejores {
        let doc: TantivyDocument = buscador.doc(direccion)?;
        let texto = texto_de(&doc, campo_texto);
        let clase = texto_de(&doc, campos.clase);
        let titulo = Some(texto_de(&doc, campos.titulo)).filter(|t| !t.is_empty());
        let equivalentes = if otros.is_empty() {
            Vec::new()
        } else {
            let en_pagina: BTreeSet<String> = tokens::tokens_indice(&texto)
                .into_iter()
                .chain(tokens::tokens_indice(titulo.as_deref().unwrap_or("")))
                .map(|t| t.text)
                .filter(|t| otros.contains(t.as_str()))
                .collect();
            en_pagina.into_iter().collect()
        };
        resultados.push(Resultado {
            maquina: texto_de(&doc, campos.maquina),
            nota: clase == CLASE_NOTA,
            lectura: clase == CLASE_LECTURA,
            titulo,
            tipo: Tipo::de_clave(&texto_de(&doc, campos.tipo)).map(Tipo::nombre),
            ocr: doc.get_first(campos.ocr).and_then(|v| v.as_u64()) == Some(1),
            archivo: texto_de(&doc, campos.archivo),
            pagina: u64_de(&doc, campos.pagina).unwrap_or_default(),
            hoja: u64_de(&doc, campos.hoja),
            saltos: saltos_de(marcas_de(&doc, campos), marcar.buscados),
            puntuacion,
            fragmento: fragmento(&generador, &texto),
            equivalentes,
        });
    }
    resultados.sort_by(|a, b| {
        b.puntuacion.total_cmp(&a.puntuacion).then_with(|| {
            (&a.maquina, &a.archivo, a.pagina).cmp(&(&b.maquina, &b.archivo, b.pagina))
        })
    });
    Ok(resultados)
}

/// Fragmento de contexto con lo buscado resaltado; si lo buscado no está en
/// el texto (solo en el nombre de la máquina), el principio de la página.
fn fragmento(generador: &SnippetGenerator, texto: &str) -> Vec<Trozo> {
    let snippet = generador.snippet(texto);
    if snippet.is_empty() {
        return vec![Trozo {
            texto: principio(texto, MAX_FRAGMENTO),
            resaltado: false,
        }];
    }
    let mut partes = trocear(snippet.fragment(), snippet.highlighted());
    let rango = snippet.fragment_range();
    if rango.start > 0 {
        partes.insert(
            0,
            Trozo {
                texto: "…".into(),
                resaltado: false,
            },
        );
    }
    if rango.end < texto.trim_end().len() {
        partes.push(Trozo {
            texto: "…".into(),
            resaltado: false,
        });
    }
    partes
}

fn principio(texto: &str, max: usize) -> String {
    let limpio = juntar_espacios(texto.trim());
    match limpio.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &limpio[..i]),
        None => limpio,
    }
}

fn trocear(fragmento: &str, resaltados: &[std::ops::Range<usize>]) -> Vec<Trozo> {
    let mut rangos = resaltados.to_vec();
    rangos.sort_by_key(|r| r.start);
    let mut partes = Vec::new();
    let mut desde = 0;
    for r in rangos {
        if r.start < desde {
            continue; // solapado con el anterior
        }
        partes.push((fragmento[desde..r.start].to_string(), false));
        partes.push((fragmento[r.clone()].to_string(), true));
        desde = r.end;
    }
    partes.push((fragmento[desde..].to_string(), false));
    partes
        .into_iter()
        .filter(|(t, _)| !t.is_empty())
        .map(|(t, r)| Trozo {
            texto: juntar_espacios(&t),
            resaltado: r,
        })
        .collect()
}

/// Cada racha de espacios o saltos de línea pasa a ser un solo espacio.
fn juntar_espacios(texto: &str) -> String {
    let mut salida = String::with_capacity(texto.len());
    let mut anterior_espacio = false;
    for c in texto.chars() {
        if c.is_whitespace() {
            if !anterior_espacio {
                salida.push(' ');
            }
            anterior_espacio = true;
        } else {
            salida.push(c);
            anterior_espacio = false;
        }
    }
    salida
}

/// Línea de cabecera de un resultado en la terminal.
pub fn cabecera(r: &Resultado) -> String {
    let titulo = r
        .titulo
        .as_deref()
        .map_or(String::new(), |t| format!(" · {t}"));
    if r.nota {
        return format!("{} · ficha · nota {}{titulo}", r.maquina, r.pagina);
    }
    if r.lectura {
        let ocr = if r.ocr { " · OCR" } else { "" };
        return format!(
            "{} · {} · pág. {}{ocr} [funcionamiento]",
            r.maquina, r.archivo, r.pagina
        );
    }
    let tipo = r.tipo.map_or(String::new(), |t| format!(" [{t}]"));
    let ocr = if r.ocr { " · OCR" } else { "" };
    let hoja = r.hoja.map_or(String::new(), |h| format!(" (hoja {h})"));
    format!(
        "{} · {} · pág. {}{hoja}{titulo}{ocr}{tipo}",
        r.maquina, r.archivo, r.pagina
    )
}

/// Un salto como se enseña: `I:5.2 → hoja 13, col. 5 (pág. 6)`.
pub fn texto_salto(m: &Marca) -> String {
    let donde = m.destino.map_or(" (no está en este PDF)".to_string(), |p| {
        format!(" (pág. {p})")
    });
    format!(
        "{} → hoja {}, col. {}{donde}",
        m.referencia, m.hoja, m.columna
    )
}

/// Aviso de las palabras corregidas: «Sin X; resultados para Y».
pub fn aviso_correcciones(correcciones: &[Correccion]) -> Option<String> {
    if correcciones.is_empty() {
        return None;
    }
    let escritas: Vec<String> = correcciones
        .iter()
        .map(|c| format!("«{}»", c.escrita))
        .collect();
    let buscadas: Vec<String> = correcciones
        .iter()
        .map(|c| format!("«{}»", c.buscada))
        .collect();
    Some(format!(
        "Sin {}; resultados para {}.",
        escritas.join(", "),
        buscadas.join(", ")
    ))
}

/// Ejecuta el subcomando `search` e imprime los resultados.
pub fn ejecutar(
    dir_indice: &Path,
    consulta: &str,
    maquina: Option<&str>,
    tipo: Option<&str>,
    limite: usize,
) -> Result<()> {
    let carpeta = maquina
        .map(|m| resolver_maquina(dir_indice, m))
        .transpose()?;
    let tipo = tipo.map(resolver_tipo).transpose()?;
    let (sinonimos, _) = Sinonimos::cargar()?;
    let op = Opciones {
        maquina: carpeta.as_deref(),
        tipo,
        sinonimos: &sinonimos,
        erratas: true,
        limite,
    };
    let Busqueda {
        resultados,
        correcciones,
    } = buscar_con(dir_indice, consulta, &op)?;
    if let Some(aviso) = aviso_correcciones(&correcciones) {
        println!("{aviso}\n");
    }
    if resultados.is_empty() {
        let mut donde = Vec::new();
        if let Some(c) = &carpeta {
            donde.push(format!(" en {c}"));
        }
        if let Some(t) = tipo {
            donde.push(format!(" en planos de tipo {}", t.nombre()));
        }
        println!("Sin resultados para «{consulta}»{}.", donde.concat());
        return Ok(());
    }
    let color = std::io::stdout().is_terminal();
    for r in &resultados {
        println!("{}", cabecera(r));
        let mut linea = String::new();
        for Trozo { texto, resaltado } in &r.fragmento {
            if *resaltado && color {
                linea.push_str(&format!("\x1b[1m{texto}\x1b[0m"));
            } else {
                linea.push_str(texto);
            }
        }
        println!("    {}", linea.trim());
        for m in &r.saltos {
            println!("    {}", texto_salto(m));
        }
        println!();
    }
    Ok(())
}
