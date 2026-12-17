//! Búsqueda en el índice.
//!
//! No se usa el QueryParser de tantivy: la consulta pasa por el mismo
//! tokenizador que el texto, así que `-KM3`, `X1:15` o `=A1+P2-KM3` nunca se
//! interpretan como exclusión, campo u operador.
//!
//! Cada palabra de la consulta se busca también con sus sinónimos y, si no
//! sale en ningún plano, con los términos que la contienen (trozos: `KM3` por
//! `11KM3`) o, si no hay, con la palabra más parecida que sí sale (erratas).
//! Las notas de las fichas que coinciden van antes que las páginas, y
//! detrás de ellas unas pocas páginas de los documentos de funcionamiento
//! (`lectura/`), que solo se encuentran por los elementos buscados.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::IsTerminal;
use std::path::Path;

use anyhow::{Context, Result, bail};
use tantivy::collector::{DocSetCollector, TopDocs};
use tantivy::query::{
    BooleanQuery, BoostQuery, ConstScoreQuery, DisjunctionMaxQuery, Occur, PhraseQuery, Query,
    TermQuery,
};
use tantivy::schema::{Field, IndexRecordOption, Value};
use tantivy::snippet::SnippetGenerator;
use tantivy::{
    DocAddress, DocId, DocSet, Index, Score, Searcher, SegmentReader, TERMINATED, TantivyDocument,
    Term,
};

use crate::cruzadas::Marca;
use crate::erratas;
use crate::index::{
    self, CLASE_FICHA, CLASE_FILA, CLASE_LECTURA, CLASE_NOTA, CLASE_PAGINA, CLASE_PDF, CLASE_TABLA,
    Campos, FilaGuardada,
};
use crate::parciales::{self, Encaje};
use crate::sinonimos::{self, Sinonimos};
use crate::tablas;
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
/// Filas de hojas de cálculo como mucho delante de los esquemas. Si lo
/// buscado no sale en ningún esquema, no hay tope.
pub const MAX_FILAS: usize = 3;
/// Largo del contexto de una fila; las celdas con lo buscado van siempre.
const MAX_FILA: usize = 240;
/// Largo de cada celda sin nada de lo buscado.
const MAX_CELDA: usize = 80;
/// Términos que se buscan como mucho por un trozo (los de más páginas): con
/// una sola letra escrita pueden ser miles.
const MAX_PARCIALES: usize = 200;
/// De ellos, los que se enseñan para elegir.
const MAX_ENSENADOS: usize = 12;
/// Con más términos que estos, el trozo es muy corto para enseñar los saltos
/// de cada página (saldrían casi todos).
const MAX_PARA_SALTOS: usize = 5;

/// Trozo del fragmento de contexto; `resaltado` si es lo que se buscó.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Trozo {
    pub texto: String,
    pub resaltado: bool,
}

#[derive(Debug, serde::Serialize)]
pub struct Resultado {
    pub maquina: String,
    /// Archivo del PDF o de la hoja de cálculo, o `ficha.md` en las notas.
    pub archivo: String,
    /// Página del PDF, número de la nota en la ficha o de la fila en la tabla.
    pub pagina: u64,
    /// En las filas de una hoja de cálculo, el nombre de la hoja.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tabla: Option<String>,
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

/// Trozo escrito que no sale entero en los planos y lo que lo contiene.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Parcial {
    pub escrita: String,
    /// Las que salen en más páginas, por orden (`9KM1`, `11KM3`, `11KM12`).
    pub encontradas: Vec<String>,
    /// Cuántas más hay.
    pub mas: usize,
}

#[derive(Debug)]
pub struct Busqueda {
    pub resultados: Vec<Resultado>,
    pub correcciones: Vec<Correccion>,
    /// Vacío si no hay resultados.
    pub parciales: Vec<Parcial>,
}

/// Cómo buscar.
pub struct Opciones<'a> {
    /// Solo esta máquina: nombre exacto de la carpeta (`resolver_maquina`).
    pub maquina: Option<&'a str>,
    /// Solo dentro de esta carpeta, con sus subcarpetas, o de este PDF: ruta
    /// exacta desde la carpeta de datos (`prensa15/puller`; `resolver_carpeta`).
    pub dentro: Option<&'a str>,
    /// Solo PDFs de este tipo (las notas de las fichas salen igual).
    pub tipo: Option<Tipo>,
    pub sinonimos: &'a Sinonimos,
    /// Corregir palabras que no salen en ningún plano.
    pub erratas: bool,
    /// Buscar por trozos lo que no sale entero (`KM3` por `11KM3`).
    pub parciales: bool,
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

/// Subcarpeta con archivos (suyos o de las carpetas que tiene dentro).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Subcarpeta {
    pub nombre: String,
    /// PDFs y hojas de cálculo que hay dentro, a cualquier nivel.
    pub pdfs: usize,
}

/// PDF u hoja de cálculo que está directamente en una carpeta.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PdfCarpeta {
    pub nombre: String,
    /// Ruta dentro de la carpeta de la máquina.
    pub archivo: String,
    /// Páginas, o filas si es una hoja de cálculo.
    pub paginas: u64,
    /// Hoja de cálculo.
    pub tabla: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tipo: Option<&'static str>,
    /// Documento de funcionamiento (`lectura/`).
    pub lectura: bool,
}

/// Lo que hay en una carpeta, por orden de nombre.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Carpeta {
    pub subcarpetas: Vec<Subcarpeta>,
    pub pdfs: Vec<PdfCarpeta>,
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

/// Contenido de una carpeta (`prensa15/puller`, ruta exacta) según el índice;
/// con la ruta vacía, las máquinas. None si no existe o es un archivo.
pub fn contenido_carpeta(dir_indice: &Path, ruta: &str) -> Result<Option<Carpeta>> {
    let indice = abrir(dir_indice)?;
    let (_, campos) = index::esquema();
    let buscador = indice.reader()?.searcher();
    let maquinas = terminos_de_campo(&buscador, campos.carpeta)?;
    let archivos = BooleanQuery::union(vec![
        termino(campos.clase, CLASE_PDF),
        termino(campos.clase, CLASE_TABLA),
    ]);
    let mut filtros: Vec<(Occur, Box<dyn Query>)> = vec![(Occur::Must, Box::new(archivos))];
    let mut subcarpetas: BTreeMap<String, usize> = BTreeMap::new();
    let mut prefijo = String::new();
    if ruta.is_empty() {
        // También las que solo tienen ficha
        subcarpetas.extend(maquinas.iter().map(|m| (m.clone(), 0)));
    } else {
        filtros.push(filtro(campos.dentro, ruta));
        prefijo = format!("{ruta}/");
    }
    let mut pdfs = Vec::new();
    for direccion in buscador.search(&BooleanQuery::new(filtros), &DocSetCollector)? {
        let doc: TantivyDocument = buscador.doc(direccion)?;
        let archivo = texto_de(&doc, campos.archivo);
        let entera = format!("{}/{archivo}", texto_de(&doc, campos.carpeta));
        let Some(resto) = entera.strip_prefix(&prefijo) else {
            continue; // la ruta es la del propio PDF
        };
        if let Some((sub, _)) = resto.split_once('/') {
            *subcarpetas.entry(sub.to_string()).or_default() += 1;
        } else {
            pdfs.push(PdfCarpeta {
                nombre: resto.to_string(),
                paginas: u64_de(&doc, campos.pagina).unwrap_or_default(),
                tipo: Tipo::de_clave(&texto_de(&doc, campos.tipo)).map(Tipo::nombre),
                tabla: tablas::es_tabla(&archivo),
                lectura: index::es_lectura(&archivo),
                archivo,
            });
        }
    }
    if subcarpetas.is_empty() && pdfs.is_empty() && !ruta.is_empty() && !maquinas.contains(ruta) {
        return Ok(None);
    }
    pdfs.sort_by(|a, b| a.nombre.cmp(&b.nombre));
    Ok(Some(Carpeta {
        subcarpetas: subcarpetas
            .into_iter()
            .map(|(nombre, pdfs)| Subcarpeta { nombre, pdfs })
            .collect(),
        pdfs,
    }))
}

/// Ruta exacta de la carpeta (o del PDF) que el usuario escribe: la máquina
/// como en `resolver_maquina` y las subcarpetas con la misma manga ancha
/// (`prensa 15/Puller` es `prensa-15/puller`).
pub fn resolver_carpeta(dir_indice: &Path, escrita: &str) -> Result<String> {
    let mut partes = escrita.split('/').filter(|p| !p.trim().is_empty());
    let Some(primera) = partes.next() else {
        bail!("falta la carpeta; por ejemplo prensa15/puller");
    };
    let maquina = resolver_maquina(dir_indice, primera)?;
    let claves: Vec<String> = partes.map(tokens::clave_maquina).collect();
    if claves.is_empty() {
        return Ok(maquina);
    }
    let indice = abrir(dir_indice)?;
    let (_, campos) = index::esquema();
    let buscador = indice.reader()?.searcher();
    let prefijo = format!("{maquina}/");
    let rutas = terminos_de_campo(&buscador, campos.dentro)?;
    let de_la_maquina = || rutas.iter().filter(|r| r.starts_with(&prefijo));
    let coinciden: Vec<&str> = de_la_maquina()
        .filter(|r| {
            r[prefijo.len()..]
                .split('/')
                .map(tokens::clave_maquina)
                .eq(claves.iter().cloned())
        })
        .map(String::as_str)
        .collect();
    match coinciden.as_slice() {
        [una] => Ok((*una).to_string()),
        [] => {
            let carpetas: Vec<&str> = de_la_maquina()
                .filter(|r| !es_pdf(r) && !tablas::es_tabla(r))
                .map(String::as_str)
                .collect();
            if carpetas.is_empty() {
                bail!("no existe la carpeta «{escrita}»: {maquina} no tiene subcarpetas");
            }
            bail!(
                "no existe la carpeta «{escrita}». Carpetas de {maquina}: {}",
                carpetas.join(", ")
            )
        }
        varias => bail!(
            "«{escrita}» puede ser {}; escribe el nombre exacto",
            varias.join(" o ")
        ),
    }
}

fn es_pdf(ruta: &str) -> bool {
    Path::new(ruta)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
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

/// Qué pasa si lo buscado está en el nombre de la máquina o de una subcarpeta.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Nombres {
    /// Vale como si estuviera en la página: `prensa 15` da todas las suyas.
    Valen,
    /// Vale, pero alguna palabra tiene que estar en la página. En las notas,
    /// en las tablas y dentro de una carpeta, donde todo lleva ya su nombre.
    NoBastan,
    /// Solo cuenta lo que pone en la página (dentro de un PDF).
    NoCuentan,
}

/// Construye la consulta. `grupos`: por cada palabra de la consulta, los
/// términos que valen (el primero es el principal; los demás, sinónimos).
/// Todos los grupos son obligatorios (en el texto, en el título o, según
/// `nombres`, en el nombre de la máquina o de las subcarpetas o en la cabecera
/// de una tabla), con un extra si están en el título y otro si los principales
/// aparecen como frase. `campo_texto`: `texto`, `lectura` en los documentos de
/// funcionamiento o `celdas` en las tablas.
fn construir_consulta(
    buscador: &Searcher,
    campos: &Campos,
    campo_texto: Field,
    grupos: &[Vec<String>],
    filtros: Vec<(Occur, Box<dyn Query>)>,
    nombres: Nombres,
) -> Result<Box<dyn Query>> {
    let mut partes: Vec<(Occur, Box<dyn Query>)> = Vec::new();
    for grupo in grupos {
        let mut alguno: Vec<Box<dyn Query>> = Vec::new();
        for t in grupo {
            alguno.push(termino(campo_texto, t));
            if nombres != Nombres::NoCuentan {
                alguno.push(termino(campos.maquina, t));
                alguno.push(termino(campos.subcarpetas, t));
                if campo_texto == campos.celdas {
                    alguno.push(termino(campos.cabeceras, t));
                }
            }
            alguno.push(Box::new(ConstScoreQuery::new(
                termino(campos.titulo, t),
                extra_titulo(buscador, campos, t)?,
            )));
        }
        partes.push((Occur::Must, Box::new(BooleanQuery::union(alguno))));
        partes.push((
            Occur::Should,
            Box::new(BoostQuery::new(
                Box::new(DisjunctionMaxQuery::new(
                    grupo.iter().map(|t| termino(campos.apuntada, t)).collect(),
                )),
                PESO_APUNTADA,
            )),
        ));
    }
    if grupos.len() >= 2 {
        for campo in [campo_texto, campos.maquina] {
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
    if nombres == Nombres::NoBastan {
        let en_texto: Vec<Box<dyn Query>> = grupos
            .iter()
            .flatten()
            .flat_map(|t| [termino(campo_texto, t), termino(campos.titulo, t)])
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
/// o una subcarpeta (`prensa 15 Y12`, `puller Y12`) y se ignoran si no (`Y12
/// bobina`). Sin elementos, None.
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
            for campo in [campos.maquina, campos.subcarpetas] {
                if buscador.doc_freq(&Term::from_field_text(campo, t))? > 0 {
                    de_maquina.push(termino(campo, t));
                }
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

/// ¿Sale el término en algún documento, en alguno de esos campos?
fn existe(buscador: &Searcher, donde: &[Field], t: &str) -> Result<bool> {
    for campo in donde {
        if buscador.doc_freq(&Term::from_field_text(*campo, t))? > 0 {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Palabras de letras de esos campos y en cuántos documentos salen, para
/// corregir erratas.
fn diccionario(buscador: &Searcher, donde: &[Field]) -> Result<HashMap<String, u64>> {
    let mut palabras: HashMap<String, u64> = HashMap::new();
    for segmento in buscador.segment_readers() {
        for campo in donde {
            let invertido = segmento.inverted_index(*campo)?;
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

/// Dónde se busca, para saber si lo escrito sale entero ahí: que lo tenga
/// otra máquina no quita de buscarlo por trozos en esta.
struct Alcance {
    /// Campos en los que se busca.
    campos: Vec<Field>,
    /// Páginas de los planos. Los manuales no cuentan (en el del variador hay
    /// un KM1 de ejemplo que no es el de la máquina) salvo que no haya más.
    planos: HashSet<DocAddress>,
    /// Todas las páginas y las notas de las fichas.
    todo: HashSet<DocAddress>,
    /// Filas de las hojas de cálculo. Que algo salga entero en una tabla no
    /// quita de buscarlo por trozos en los planos: la leyenda dice `KM3` y en
    /// el esquema es `11KM3`.
    filas: HashSet<DocAddress>,
}

impl Alcance {
    /// `filtros`: los de la búsqueda para una clase de documento.
    fn nuevo(
        buscador: &Searcher,
        campos: &Campos,
        op: &Opciones,
        solo_lectura: bool,
        nombres: Nombres,
        filtros: impl Fn(&str) -> Vec<(Occur, Box<dyn Query>)>,
    ) -> Result<Self> {
        let documentos = |clase: &str, extra: Option<(Occur, Box<dyn Query>)>| {
            let mut f = filtros(clase);
            f.extend(extra);
            buscador.search(&BooleanQuery::new(f), &DocSetCollector)
        };
        let texto = if solo_lectura {
            campos.lectura
        } else {
            campos.texto
        };
        let mut donde = vec![texto, campos.titulo];
        if nombres != Nombres::NoCuentan {
            donde.extend([campos.maquina, campos.subcarpetas, campos.cabeceras]);
        }
        donde.push(campos.celdas);
        let filas = documentos(CLASE_FILA, None)?;
        if solo_lectura {
            let paginas = documentos(CLASE_LECTURA, None)?;
            return Ok(Self {
                campos: donde,
                planos: paginas.clone(),
                todo: paginas,
                filas,
            });
        }
        let del_tipo = |t: Tipo| filtro(campos.tipo, t.clave());
        let paginas = documentos(CLASE_PAGINA, op.tipo.map(del_tipo))?;
        let mut planos = paginas.clone();
        if op.tipo.is_none() {
            let manuales = documentos(CLASE_PAGINA, Some(del_tipo(Tipo::Manual)))?;
            planos.retain(|d| !manuales.contains(d));
            if planos.is_empty() {
                planos = manuales;
            }
        }
        let mut todo = paginas;
        todo.extend(documentos(CLASE_NOTA, None)?);
        Ok(Self {
            campos: donde,
            planos,
            todo,
            filas,
        })
    }

    /// ¿Sale el término, entero, en alguno de esos documentos?
    fn sale(&self, buscador: &Searcher, documentos: &HashSet<DocAddress>, t: &str) -> Result<bool> {
        for (n, segmento) in buscador.segment_readers().iter().enumerate() {
            for campo in &self.campos {
                let term = Term::from_field_text(*campo, t);
                let invertido = segmento.inverted_index(*campo)?;
                let Some(mut paginas) = invertido.read_postings(&term, IndexRecordOption::Basic)?
                else {
                    continue;
                };
                while paginas.doc() != TERMINATED {
                    if documentos.contains(&DocAddress::new(n as u32, paginas.doc())) {
                        return Ok(true);
                    }
                    paginas.advance();
                }
            }
        }
        Ok(false)
    }

    /// Términos que contienen lo escrito (ver `parciales::encaje`), los que
    /// salen en más páginas primero. Nada si alguno de `grupo` (lo escrito y
    /// sus sinónimos) ya sale entero en los planos.
    fn parciales(&self, buscador: &Searcher, grupo: &[String]) -> Result<Vec<String>> {
        let escrito = grupo[0].as_str();
        // Entero en una tabla: los trozos, solo en los planos
        let mut en_tablas = false;
        for t in grupo {
            en_tablas = en_tablas || self.sale(buscador, &self.filas, t)?;
        }
        let todos: HashSet<DocAddress> = self.todo.union(&self.filas).copied().collect();
        let mut documentos = if en_tablas { &self.planos } else { &todos };
        for t in grupo {
            if self.sale(buscador, &self.planos, t)? {
                return Ok(Vec::new());
            }
            if self.sale(buscador, &self.todo, t)? {
                // Una palabra se entiende igual en un manual o en una nota;
                // una referencia hay que buscarla en los planos
                if sinonimos::es_palabra(t) {
                    return Ok(Vec::new());
                }
                documentos = &self.planos;
            }
        }
        let mut hallados: HashMap<String, (Encaje, usize)> = HashMap::new();
        for (n, segmento) in buscador.segment_readers().iter().enumerate() {
            for campo in &self.campos {
                let invertido = segmento.inverted_index(*campo)?;
                let mut terminos = invertido.terms().stream()?;
                while terminos.advance() {
                    let Ok(t) = std::str::from_utf8(terminos.key()) else {
                        continue;
                    };
                    let Some(encaje) = parciales::encaje(escrito, t) else {
                        continue;
                    };
                    let mut paginas = invertido
                        .read_postings_from_terminfo(terminos.value(), IndexRecordOption::Basic)?;
                    let mut veces = 0;
                    while paginas.doc() != TERMINATED {
                        if documentos.contains(&DocAddress::new(n as u32, paginas.doc())) {
                            veces += 1;
                        }
                        paginas.advance();
                    }
                    if veces > 0 {
                        hallados.entry(t.to_string()).or_insert((encaje, 0)).1 += veces;
                    }
                }
            }
        }
        // Con el número completo, si hay alguno: KM3 da 11KM3 y no 11KM30
        let mejor = hallados.values().map(|(e, _)| *e).min();
        hallados.retain(|_, (e, _)| Some(*e) == mejor);
        // 11KM3:A1 se indexa también como 11KM3: con el corto basta
        let mut salida: Vec<(&String, usize)> = hallados
            .iter()
            .filter(|(t, _)| {
                !tokens::tokens_indice(t)
                    .iter()
                    .any(|v| v.text != **t && hallados.contains_key(&v.text))
            })
            .map(|(t, (_, veces))| (t, *veces))
            .collect();
        salida.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        Ok(salida.into_iter().map(|(t, _)| t.clone()).collect())
    }
}

/// Orden con los números por su valor: `9KM1`, `11KM3`, `11KM12`.
fn clave_orden(t: &str) -> Vec<(u64, String)> {
    let mut partes = Vec::new();
    let mut resto = t;
    while !resto.is_empty() {
        let letras = resto
            .find(|c: char| c.is_ascii_digit())
            .unwrap_or(resto.len());
        if letras > 0 {
            partes.push((u64::MAX, resto[..letras].to_string()));
            resto = &resto[letras..];
        }
        let cifras = resto
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(resto.len());
        if cifras > 0 {
            let valor = resto[..cifras].parse().unwrap_or(u64::MAX);
            partes.push((valor, resto[..cifras].to_string()));
            resto = &resto[cifras..];
        }
    }
    partes
}

/// Lo que se enseña de un trozo: las referencias, en mayúsculas.
fn parcial(escrito: &str, terminos: &[String]) -> Parcial {
    let mut elegidos: Vec<&String> = terminos.iter().take(MAX_ENSENADOS).collect();
    elegidos.sort_by_cached_key(|t| clave_orden(t));
    let es_referencia = |t: &str| t.chars().any(|c| c.is_ascii_digit());
    let mostrar = |t: &str| {
        if es_referencia(t) {
            t.to_uppercase()
        } else {
            t.to_string()
        }
    };
    let referencias = elegidos.iter().all(|t| es_referencia(t));
    Parcial {
        escrita: if referencias {
            escrito.to_uppercase()
        } else {
            mostrar(escrito)
        },
        mas: terminos.len() - elegidos.len(),
        encontradas: elegidos.into_iter().map(|t| mostrar(t)).collect(),
    }
}

/// Los trozos, con solo lo que lleva a algún resultado: con `bomba KM3`, los
/// KM3 que están en una hoja con bomba. Nada si no hay resultados.
fn parciales_con_resultado(
    trozos: &[(String, Vec<String>)],
    palabras: usize,
    resultados: &[Resultado],
) -> Vec<Parcial> {
    if resultados.is_empty() {
        return Vec::new();
    }
    let salen: HashSet<&String> = resultados.iter().flat_map(|r| &r.equivalentes).collect();
    trozos
        .iter()
        .map(|(escrito, hallados)| {
            let mut utiles = hallados.clone();
            if palabras > 1 {
                utiles.retain(|t| salen.contains(t));
            }
            // Los nombres de máquina y de carpeta no están en la página
            if utiles.is_empty() {
                utiles.clone_from(hallados);
            }
            parcial(escrito, &utiles)
        })
        .collect()
}

/// Lo que se busca en lugar de la consulta tal cual.
struct Interpretada {
    /// Por cada palabra, los términos que valen (el primero, el principal).
    grupos: Vec<Vec<String>>,
    correcciones: Vec<Correccion>,
    /// Cada trozo y los términos que lo contienen, los de más páginas primero.
    trozos: Vec<(String, Vec<String>)>,
    /// Términos de trozos muy cortos: no eligen saltos.
    sin_saltos: BTreeSet<String>,
}

/// Términos de cada palabra de la consulta: ella misma, las que la contienen
/// o su corrección, y sus sinónimos. `donde`: campos en los que se mira si una
/// palabra existe. `alcance`: None si no se busca por trozos.
fn interpretar(
    buscador: &Searcher,
    donde: &[Field],
    terminos: &[String],
    op: &Opciones,
    alcance: Option<&Alcance>,
) -> Result<Interpretada> {
    let mut grupos = Vec::new();
    let mut correcciones = Vec::new();
    let mut trozos = Vec::new();
    let mut sin_saltos = BTreeSet::new();
    let mut dicc: Option<HashMap<String, u64>> = None;
    for t in terminos {
        let con_sinonimos = |t: &str| {
            let mut g = vec![t.to_string()];
            g.extend(op.sinonimos.de(t).iter().cloned());
            g
        };
        let mut grupo = con_sinonimos(t);
        if let Some(a) = alcance {
            let hallados = a.parciales(buscador, &grupo)?;
            if !hallados.is_empty() {
                if hallados.len() > MAX_PARA_SALTOS {
                    sin_saltos.extend(hallados.iter().cloned());
                }
                grupo.extend(hallados.iter().take(MAX_PARCIALES).cloned());
                trozos.push((t.clone(), hallados));
                grupos.push(grupo);
                continue;
            }
        }
        let mut alguno_existe = false;
        for g in &grupo {
            if existe(buscador, donde, g)? {
                alguno_existe = true;
                break;
            }
        }
        if !alguno_existe && op.erratas && erratas::errores_admitidos(t.chars().count()) > 0 {
            if dicc.is_none() {
                dicc = Some(diccionario(buscador, donde)?);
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
    Ok(Interpretada {
        grupos,
        correcciones,
        trozos,
        sin_saltos,
    })
}

fn texto_de(doc: &TantivyDocument, campo: Field) -> String {
    doc.get_first(campo)
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string()
}

/// Busca en todas las máquinas, sin sinónimos, trozos ni erratas.
pub fn buscar(dir_indice: &Path, consulta: &str, limite: usize) -> Result<Vec<Resultado>> {
    buscar_en(dir_indice, consulta, None, limite)
}

/// Busca solo en una máquina (`maquina` es el nombre exacto de la carpeta,
/// por ejemplo el que da `resolver_maquina`), o en todas si es None. Sin
/// sinónimos, trozos ni erratas.
pub fn buscar_en(
    dir_indice: &Path,
    consulta: &str,
    maquina: Option<&str>,
    limite: usize,
) -> Result<Vec<Resultado>> {
    let ninguno = Sinonimos::ninguno();
    let op = Opciones {
        maquina,
        dentro: None,
        tipo: None,
        sinonimos: &ninguno,
        erratas: false,
        parciales: false,
        limite,
    };
    Ok(buscar_con(dir_indice, consulta, &op)?.resultados)
}

/// ¿Es una carpeta `lectura/`, está dentro de una o es uno de sus PDFs?
fn dentro_de_lectura(ruta: &str) -> bool {
    ruta.split('/').skip(1).any(index::es_carpeta_lectura)
}

/// Busca con todas las opciones: primero las notas de las fichas en cuyo
/// texto sale lo buscado, luego unas pocas filas de las hojas de cálculo, los
/// documentos de funcionamiento, los esquemas y, al final, los manuales:
/// pueden tener cientos de páginas y taparían los esquemas.
pub fn buscar_con(dir_indice: &Path, consulta: &str, op: &Opciones) -> Result<Busqueda> {
    let terminos = tokens::terminos_consulta(consulta);
    if terminos.is_empty() {
        bail!("la consulta {consulta:?} no tiene nada que buscar");
    }
    let indice = abrir(dir_indice)?;
    let (_, campos) = index::esquema();
    let lector = indice.reader()?;
    let buscador = lector.searcher();
    // Dentro de lectura/ se busca en su texto, también por palabras
    let solo_lectura = op.dentro.is_some_and(dentro_de_lectura);
    let nombres = match op.dentro {
        None => Nombres::Valen,
        Some(r) if es_pdf(r) => Nombres::NoCuentan,
        Some(_) => Nombres::NoBastan,
    };
    let mut donde = vec![
        campos.texto,
        campos.titulo,
        campos.maquina,
        campos.subcarpetas,
        campos.celdas,
        campos.cabeceras,
    ];
    if solo_lectura {
        donde.push(campos.lectura);
    }
    let filtros = |clase: &str| {
        let mut f = vec![filtro(campos.clase, clase)];
        if let Some(m) = op.maquina {
            f.push(filtro(campos.carpeta, m));
        }
        if let Some(d) = op.dentro {
            f.push(filtro(campos.dentro, d));
        }
        f
    };
    let alcance = op
        .parciales
        .then(|| Alcance::nuevo(&buscador, &campos, op, solo_lectura, nombres, filtros))
        .transpose()?;
    let Interpretada {
        grupos,
        correcciones,
        trozos,
        sin_saltos,
    } = interpretar(&buscador, &donde, &terminos, op, alcance.as_ref())?;
    // Lo que se busca en lugar de lo escrito: se resalta si sale en la página
    let otros: BTreeSet<&str> = grupos
        .iter()
        .zip(&terminos)
        .flat_map(|(g, t)| g.iter().filter(move |x| *x != t))
        .map(String::as_str)
        .collect();
    // Todo lo que se busca: para elegir los saltos de cada página
    let buscados: BTreeSet<&str> = grupos
        .iter()
        .flatten()
        .filter(|t| !sin_saltos.contains(*t) || terminos.contains(t))
        .map(String::as_str)
        .collect();
    let marcar = Resaltar {
        otros: &otros,
        buscados: &buscados,
    };

    // Filas de las hojas de cálculo: como las notas, solo si algo de lo
    // buscado está en la propia fila. Sin tipo: salen se elija el que se elija.
    let q_filas = construir_consulta(
        &buscador,
        &campos,
        campos.celdas,
        &grupos,
        filtros(CLASE_FILA),
        Nombres::NoBastan,
    )?;
    let filas = buscador.search(
        &*q_filas,
        &TopDocs::with_limit(op.limite.max(1)).order_by_score(),
    )?;
    let filas = recoger(&buscador, &campos, campos.celdas, &*q_filas, filas, &marcar)?;

    if solo_lectura {
        let q = construir_consulta(
            &buscador,
            &campos,
            campos.lectura,
            &grupos,
            filtros(CLASE_LECTURA),
            nombres,
        )?;
        let paginas = buscador.search(&*q, &TopDocs::with_limit(op.limite).order_by_score())?;
        let paginas = recoger(&buscador, &campos, campos.lectura, &*q, paginas, &marcar)?;
        let resultados = con_filas(Vec::new(), filas, paginas, op.limite);
        return Ok(Busqueda {
            parciales: parciales_con_resultado(&trozos, grupos.len(), &resultados),
            resultados,
            correcciones,
        });
    }

    // Notas de las fichas: solo si lo buscado sale en la propia nota
    let q_notas = construir_consulta(
        &buscador,
        &campos,
        campos.texto,
        &grupos,
        filtros(CLASE_NOTA),
        Nombres::NoBastan,
    )?;
    let notas = buscador.search(&*q_notas, &TopDocs::with_limit(op.limite).order_by_score())?;
    let notas = recoger(&buscador, &campos, campos.texto, &*q_notas, notas, &marcar)?;
    // Sitio para lo que va detrás de las notas y de las filas
    let limite = op
        .limite
        .saturating_sub(notas.len() + filas.len().min(MAX_FILAS));
    let mut resultados = Vec::new();

    // Documentos de funcionamiento: unos pocos, por los elementos buscados
    let quedan = limite.min(MAX_LECTURA);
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

    // Con un tipo elegido, solo ese; si no, todo menos los manuales y luego
    // los manuales. En una carpeta o un PDF que solo tiene manuales, salen
    // en su orden normal.
    let tandas = match op.tipo {
        Some(t) => vec![filtro(campos.tipo, t.clave())],
        None => {
            let (_, manual) = filtro(campos.tipo, Tipo::Manual.clave());
            vec![
                (Occur::MustNot, manual),
                filtro(campos.tipo, Tipo::Manual.clave()),
            ]
        }
    };
    for tanda in tandas {
        let quedan = limite.saturating_sub(resultados.len());
        if quedan == 0 {
            break;
        }
        let mut f_paginas = filtros(CLASE_PAGINA);
        f_paginas.push(tanda);
        let q_paginas = construir_consulta(
            &buscador,
            &campos,
            campos.texto,
            &grupos,
            f_paginas,
            nombres,
        )?;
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
    let resultados = con_filas(notas, filas, resultados, op.limite);
    Ok(Busqueda {
        parciales: parciales_con_resultado(&trozos, grupos.len(), &resultados),
        resultados,
        correcciones,
    })
}

/// Las notas, las filas de las tablas y lo demás, en ese orden. Como mucho
/// `MAX_FILAS`, para no tapar las páginas, salvo que no haya ninguna.
fn con_filas(
    mut notas: Vec<Resultado>,
    mut filas: Vec<Resultado>,
    paginas: Vec<Resultado>,
    limite: usize,
) -> Vec<Resultado> {
    if !paginas.is_empty() {
        filas.truncate(MAX_FILAS);
    }
    notas.extend(filas);
    notas.extend(paginas);
    notas.truncate(limite);
    notas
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
/// saca el fragmento (`texto`, `lectura` en los documentos de funcionamiento o
/// `celdas` en las filas de las tablas).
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
        let fila = (clase == CLASE_FILA).then(|| {
            serde_json::from_str::<FilaGuardada>(&texto_de(&doc, campos.fila)).unwrap_or_default()
        });
        resultados.push(Resultado {
            maquina: texto_de(&doc, campos.maquina),
            fragmento: match &fila {
                Some(f) => fragmento_fila(&generador, &f.celdas),
                None => fragmento(&generador, &texto),
            },
            tabla: fila.map(|f| f.hoja),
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

/// Una fila de tabla con la cabecera de cada columna: `Referencia: Y12 ·
/// Descripción: válvula de subida`. Si no cabe, faltan celdas sin nada de lo
/// buscado (`…`), nunca las que lo tienen.
fn fragmento_fila(generador: &SnippetGenerator, celdas: &[(String, String)]) -> Vec<Trozo> {
    let sin_resaltar = |texto: String| Trozo {
        texto,
        resaltado: false,
    };
    let mut partes = Vec::new();
    let mut largo = 0;
    let mut falta_anterior = false;
    for (cabecera, valor) in celdas {
        let encontrada = !generador.snippet(valor).is_empty();
        let trozos = if encontrada {
            fragmento(generador, valor)
        } else {
            vec![sin_resaltar(principio(valor, MAX_CELDA))]
        };
        let mide = cabecera.chars().count()
            + trozos
                .iter()
                .map(|t| t.texto.chars().count())
                .sum::<usize>();
        let falta = !encontrada && largo + mide > MAX_FILA;
        if !(falta && falta_anterior) {
            if !partes.is_empty() {
                partes.push(sin_resaltar(" · ".into()));
            }
            if falta {
                partes.push(sin_resaltar("…".into()));
            } else {
                if !cabecera.is_empty() {
                    partes.push(sin_resaltar(format!("{cabecera}: ")));
                }
                partes.extend(trozos);
                largo += mide;
            }
        }
        falta_anterior = falta;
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
    if let Some(hoja) = &r.tabla {
        return format!(
            "{} · {} · hoja «{hoja}», fila {} [tabla]",
            r.maquina, r.archivo, r.pagina
        );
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

/// Aviso de un trozo: «KM3» no sale entero; resultados para 11KM3, 12KM3.
pub fn aviso_parcial(p: &Parcial) -> String {
    let mas = match p.mas {
        0 => String::new(),
        n => format!(" y {n} más"),
    };
    format!(
        "«{}» no sale entero en los planos; resultados para {}{mas}.",
        p.escrita,
        p.encontradas.join(", ")
    )
}

/// Ejecuta el subcomando `search` e imprime los resultados.
pub fn ejecutar(
    dir_indice: &Path,
    consulta: &str,
    maquina: Option<&str>,
    dentro: Option<&str>,
    tipo: Option<&str>,
    limite: usize,
) -> Result<()> {
    let carpeta = maquina
        .map(|m| resolver_maquina(dir_indice, m))
        .transpose()?;
    let dentro = dentro
        .map(|d| resolver_carpeta(dir_indice, d))
        .transpose()?;
    let tipo = tipo.map(resolver_tipo).transpose()?;
    let (sinonimos, _) = Sinonimos::cargar()?;
    let op = Opciones {
        maquina: carpeta.as_deref(),
        dentro: dentro.as_deref(),
        tipo,
        sinonimos: &sinonimos,
        erratas: true,
        parciales: true,
        limite,
    };
    let Busqueda {
        resultados,
        correcciones,
        parciales,
    } = buscar_con(dir_indice, consulta, &op)?;
    if let Some(aviso) = aviso_correcciones(&correcciones) {
        println!("{aviso}\n");
    }
    for p in &parciales {
        println!("{}\n", aviso_parcial(p));
    }
    if resultados.is_empty() {
        let mut donde = Vec::new();
        if let Some(c) = dentro.as_ref().or(carpeta.as_ref()) {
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
