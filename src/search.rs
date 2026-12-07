//! Búsqueda en el índice.
//!
//! No se usa el QueryParser de tantivy: la consulta pasa por el mismo
//! tokenizador que el texto, así que `-KM3`, `X1:15` o `=A1+P2-KM3` nunca se
//! interpretan como exclusión, campo u operador.

use std::io::IsTerminal;
use std::path::Path;

use anyhow::{Context, Result, bail};
use tantivy::collector::TopDocs;
use tantivy::query::{BooleanQuery, BoostQuery, Occur, PhraseQuery, Query, TermQuery};
use tantivy::schema::{IndexRecordOption, Value};
use tantivy::snippet::SnippetGenerator;
use tantivy::{Index, TantivyDocument, Term};

use crate::index::{self, Campos};
use crate::tokens;

/// Peso extra cuando los términos aparecen juntos y en orden.
const PESO_FRASE: f32 = 3.0;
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
    Ok(indice)
}

/// Construye la consulta: todos los términos obligatorios (en el texto o en
/// el nombre de la máquina) y un extra si aparecen como frase.
pub fn construir_consulta(campos: &Campos, terminos: &[String]) -> Box<dyn Query> {
    let termino = |campo, t: &str| -> Box<dyn Query> {
        Box::new(TermQuery::new(
            Term::from_field_text(campo, t),
            IndexRecordOption::WithFreqs,
        ))
    };
    let mut partes: Vec<(Occur, Box<dyn Query>)> = terminos
        .iter()
        .map(|t| {
            let alguno =
                BooleanQuery::union(vec![termino(campos.texto, t), termino(campos.maquina, t)]);
            (Occur::Must, Box::new(alguno) as Box<dyn Query>)
        })
        .collect();
    if terminos.len() >= 2 {
        for campo in [campos.texto, campos.maquina] {
            let frase = PhraseQuery::new(
                terminos
                    .iter()
                    .map(|t| Term::from_field_text(campo, t))
                    .collect(),
            );
            partes.push((
                Occur::Should,
                Box::new(BoostQuery::new(Box::new(frase), PESO_FRASE)),
            ));
        }
    }
    Box::new(BooleanQuery::new(partes))
}

pub fn buscar(dir_indice: &Path, consulta: &str, limite: usize) -> Result<Vec<Resultado>> {
    let terminos = tokens::terminos_consulta(consulta);
    if terminos.is_empty() {
        bail!("la consulta {consulta:?} no tiene nada que buscar");
    }
    let indice = abrir(dir_indice)?;
    let (_, campos) = index::esquema();
    let lector = indice.reader()?;
    let buscador = lector.searcher();
    let query = construir_consulta(&campos, &terminos);

    let mut generador = SnippetGenerator::create(&buscador, &*query, campos.texto)?;
    generador.set_max_num_chars(MAX_FRAGMENTO);

    let mejores = buscador.search(&*query, &TopDocs::with_limit(limite).order_by_score())?;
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
pub fn ejecutar(dir_indice: &Path, consulta: &str, limite: usize) -> Result<()> {
    let resultados = buscar(dir_indice, consulta, limite)?;
    if resultados.is_empty() {
        println!("Sin resultados para «{consulta}».");
        return Ok(());
    }
    let color = std::io::stdout().is_terminal();
    for r in &resultados {
        println!("{} · {} · pág. {}", r.maquina, r.archivo, r.pagina);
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
