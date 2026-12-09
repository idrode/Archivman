//! Búsqueda en el índice.
//!
//! No se usa el QueryParser de tantivy: la consulta pasa por el mismo
//! tokenizador que el texto, así que `-KM3`, `X1:15` o `=A1+P2-KM3` nunca se
//! interpretan como exclusión, campo u operador.

use std::io::IsTerminal;
use std::path::Path;

use anyhow::{Context, Result, bail};
use tantivy::collector::TopDocs;
use tantivy::query::{
    BooleanQuery, BoostQuery, ConstScoreQuery, Occur, PhraseQuery, Query, TermQuery,
};
use tantivy::schema::{IndexRecordOption, Value};
use tantivy::snippet::SnippetGenerator;
use tantivy::{DocId, Index, Score, Searcher, SegmentReader, TantivyDocument, Term};

use crate::index::{self, Campos};
use crate::tokens;

/// Peso extra cuando los términos aparecen juntos y en orden.
const PESO_FRASE: f32 = 3.0;
/// Extra cuando un término está en el título de la hoja, en veces su idf.
/// BM25 da como mucho idf × (k1 + 1) = idf × 2,2 por un término en el texto:
/// con 3, estar en el título pesa más que repetirse mucho en el texto.
const PESO_TITULO: f32 = 3.0;
/// Las hojas de lista o índice puntúan esto por su nota (salen detrás).
const FACTOR_LISTA: f32 = 0.25;
const MAX_FRAGMENTO: usize = 160;

/// Trozo del fragmento de contexto; `resaltado` si es lo que se buscó.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Trozo {
    pub texto: String,
    pub resaltado: bool,
}

#[derive(Debug, serde::Serialize)]
pub struct Resultado {
    pub maquina: String,
    pub archivo: String,
    pub pagina: u64,
    /// Título de la hoja según el cajetín, si lo hay.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub titulo: Option<String>,
    /// Página escaneada leída con OCR: el texto puede tener errores.
    pub ocr: bool,
    pub puntuacion: f32,
    /// Fragmento de contexto en trozos.
    pub fragmento: Vec<Trozo>,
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

/// Máquinas (carpetas) que hay en el índice, ordenadas.
pub fn maquinas(dir_indice: &Path) -> Result<Vec<String>> {
    let indice = abrir(dir_indice)?;
    let (_, campos) = index::esquema();
    let buscador = indice.reader()?.searcher();
    let mut nombres = std::collections::BTreeSet::new();
    for segmento in buscador.segment_readers() {
        let invertido = segmento.inverted_index(campos.carpeta)?;
        let mut terminos = invertido.terms().stream()?;
        while terminos.advance() {
            nombres.insert(String::from_utf8_lossy(terminos.key()).into_owned());
        }
    }
    Ok(nombres.into_iter().collect())
}

/// Carpeta de la máquina que el usuario escribe (`prensa 15`, `Prensa-15`...).
/// Sin distinguir mayúsculas, acentos, espacios ni guiones.
pub fn resolver_maquina(dir_indice: &Path, nombre: &str) -> Result<String> {
    let todas = maquinas(dir_indice)?;
    let clave = tokens::clave_maquina(nombre);
    let coinciden: Vec<&String> = todas
        .iter()
        .filter(|m| tokens::clave_maquina(m) == clave)
        .collect();
    match coinciden.as_slice() {
        [una] => Ok((*una).clone()),
        [] => bail!(
            "no hay ninguna máquina «{nombre}». Máquinas: {}",
            todas.join(", ")
        ),
        varias => bail!(
            "«{nombre}» puede ser {}; escribe el nombre exacto de la carpeta",
            varias
                .iter()
                .map(|s| String::as_str(s))
                .collect::<Vec<_>>()
                .join(" o ")
        ),
    }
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

/// Construye la consulta: todos los términos obligatorios (en el texto, en
/// el título de la hoja o en el nombre de la máquina), con un extra si están
/// en el título y otro si aparecen como frase. Con `carpeta`, solo esa máquina.
fn construir_consulta(
    buscador: &Searcher,
    campos: &Campos,
    terminos: &[String],
    carpeta: Option<&str>,
) -> Result<Box<dyn Query>> {
    let termino = |campo, t: &str| -> Box<dyn Query> {
        Box::new(TermQuery::new(
            Term::from_field_text(campo, t),
            IndexRecordOption::WithFreqs,
        ))
    };
    let mut partes: Vec<(Occur, Box<dyn Query>)> = Vec::new();
    for t in terminos {
        let en_titulo = ConstScoreQuery::new(
            termino(campos.titulo, t),
            extra_titulo(buscador, campos, t)?,
        );
        let alguno = BooleanQuery::union(vec![
            termino(campos.texto, t),
            termino(campos.maquina, t),
            Box::new(en_titulo),
        ]);
        partes.push((Occur::Must, Box::new(alguno)));
    }
    if terminos.len() >= 2 {
        for (campo, peso) in [(campos.texto, PESO_FRASE), (campos.maquina, PESO_FRASE)] {
            let frase = PhraseQuery::new(
                terminos
                    .iter()
                    .map(|t| Term::from_field_text(campo, t))
                    .collect(),
            );
            partes.push((
                Occur::Should,
                Box::new(BoostQuery::new(Box::new(frase), peso)),
            ));
        }
    }
    if let Some(c) = carpeta {
        let filtro = TermQuery::new(
            Term::from_field_text(campos.carpeta, c),
            IndexRecordOption::Basic,
        );
        // Filtro: obligatorio pero sin sumar nota.
        partes.push((
            Occur::Must,
            Box::new(ConstScoreQuery::new(Box::new(filtro), 0.0)),
        ));
    }
    Ok(Box::new(BooleanQuery::new(partes)))
}

/// Busca en todas las máquinas.
pub fn buscar(dir_indice: &Path, consulta: &str, limite: usize) -> Result<Vec<Resultado>> {
    buscar_en(dir_indice, consulta, None, limite)
}

/// Busca solo en una máquina (`maquina` es el nombre exacto de la carpeta,
/// por ejemplo el que da `resolver_maquina`), o en todas si es None.
pub fn buscar_en(
    dir_indice: &Path,
    consulta: &str,
    maquina: Option<&str>,
    limite: usize,
) -> Result<Vec<Resultado>> {
    let terminos = tokens::terminos_consulta(consulta);
    if terminos.is_empty() {
        bail!("la consulta {consulta:?} no tiene nada que buscar");
    }
    let indice = abrir(dir_indice)?;
    let (_, campos) = index::esquema();
    let lector = indice.reader()?;
    let buscador = lector.searcher();
    let query = construir_consulta(&buscador, &campos, &terminos, maquina)?;

    let mut generador = SnippetGenerator::create(&buscador, &*query, campos.texto)?;
    generador.set_max_num_chars(MAX_FRAGMENTO);

    // Las hojas de lista o índice puntúan menos: los esquemas salen antes.
    let recolector = TopDocs::with_limit(limite).tweak_score(|segmento: &SegmentReader| {
        let lista = segmento
            .fast_fields()
            .u64(index::CAMPO_LISTA)
            .map(|c| c.first_or_default_col(0));
        move |doc: DocId, nota: Score| match &lista {
            Ok(col) if col.get_val(doc) == 1 => nota * FACTOR_LISTA,
            _ => nota,
        }
    });
    let mejores = buscador.search(&*query, &recolector)?;
    let mut resultados = Vec::with_capacity(mejores.len());
    for (puntuacion, direccion) in mejores {
        let doc: TantivyDocument = buscador.doc(direccion)?;
        let texto_de = |campo| {
            doc.get_first(campo)
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string()
        };
        let texto = texto_de(campos.texto);
        let snippet = generador.snippet(&texto);
        let fragmento = if snippet.is_empty() {
            vec![Trozo {
                texto: principio(&texto, MAX_FRAGMENTO),
                resaltado: false,
            }]
        } else {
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
        };
        resultados.push(Resultado {
            maquina: texto_de(campos.maquina),
            titulo: Some(texto_de(campos.titulo)).filter(|t| !t.is_empty()),
            ocr: doc.get_first(campos.ocr).and_then(|v| v.as_u64()) == Some(1),
            archivo: texto_de(campos.archivo),
            pagina: doc
                .get_first(campos.pagina)
                .and_then(|v| v.as_u64())
                .unwrap_or_default(),
            puntuacion,
            fragmento,
        });
    }
    // Empates: orden estable por máquina, archivo y página.
    resultados.sort_by(|a, b| {
        b.puntuacion.total_cmp(&a.puntuacion).then_with(|| {
            (&a.maquina, &a.archivo, a.pagina).cmp(&(&b.maquina, &b.archivo, b.pagina))
        })
    });
    Ok(resultados)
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

/// Ejecuta el subcomando `search` e imprime los resultados.
pub fn ejecutar(
    dir_indice: &Path,
    consulta: &str,
    maquina: Option<&str>,
    limite: usize,
) -> Result<()> {
    let carpeta = maquina
        .map(|m| resolver_maquina(dir_indice, m))
        .transpose()?;
    let resultados = buscar_en(dir_indice, consulta, carpeta.as_deref(), limite)?;
    if resultados.is_empty() {
        match &carpeta {
            Some(c) => println!("Sin resultados para «{consulta}» en {c}."),
            None => println!("Sin resultados para «{consulta}»."),
        }
        return Ok(());
    }
    let color = std::io::stdout().is_terminal();
    for r in &resultados {
        let titulo = r
            .titulo
            .as_deref()
            .map_or(String::new(), |t| format!(" · {t}"));
        let ocr = if r.ocr { " · OCR" } else { "" };
        println!(
            "{} · {} · pág. {}{titulo}{ocr}",
            r.maquina, r.archivo, r.pagina
        );
        let mut linea = String::new();
        for Trozo { texto, resaltado } in &r.fragmento {
            if *resaltado && color {
                linea.push_str(&format!("\x1b[1m{texto}\x1b[0m"));
            } else {
                linea.push_str(texto);
            }
        }
        println!("    {}\n", linea.trim());
    }
    Ok(())
}
