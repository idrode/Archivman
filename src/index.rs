//! Indexado: un documento por página de PDF (máquina, archivo, página, texto).

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use tantivy::schema::{
    Field, INDEXED, IndexRecordOption, STORED, STRING, Schema, TextFieldIndexing, TextOptions,
};
use tantivy::{Index, TantivyDocument};

use crate::{extract, tokens};

/// Campos del índice.
pub struct Campos {
    pub maquina: Field,
    pub archivo: Field,
    pub pagina: Field,
    pub texto: Field,
}

pub fn esquema() -> (Schema, Campos) {
    let mut s = Schema::builder();
    let con_tokenizador = |nombre| {
        TextOptions::default()
            .set_indexing_options(
                TextFieldIndexing::default()
                    .set_tokenizer(nombre)
                    .set_index_option(IndexRecordOption::WithFreqsAndPositions),
            )
            .set_stored()
    };
    let campos = Campos {
        maquina: s.add_text_field("maquina", con_tokenizador(tokens::MAQUINA)),
        archivo: s.add_text_field("archivo", STRING | STORED),
        pagina: s.add_u64_field("pagina", INDEXED | STORED),
        texto: s.add_text_field("texto", con_tokenizador(tokens::TEXTO)),
    };
    (s.build(), campos)
}

/// Página identificada por máquina, archivo y número (desde 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pagina {
    pub maquina: String,
    pub archivo: String,
    pub pagina: u64,
}

#[derive(Debug, Default)]
pub struct Informe {
    pub pdfs: usize,
    pub paginas: usize,
    pub sin_texto: Vec<Pagina>,
    pub errores: Vec<(PathBuf, String)>,
}

/// Carpeta del índice por defecto: ~/.cache/archivman/indice
pub fn carpeta_por_defecto() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_default()
        .join("archivman")
        .join("indice")
}

/// Borra y vuelve a crear el índice a partir de la carpeta de datos.
pub fn indexar(datos: &Path, dir_indice: &Path) -> Result<Informe> {
    extract::comprobar_pdftotext()?;
    if !datos.is_dir() {
        bail!("no existe la carpeta de datos {}", datos.display());
    }
    preparar_carpeta(dir_indice)?;

    let (esquema, c) = esquema();
    let indice = Index::create_in_dir(dir_indice, esquema)
        .with_context(|| format!("no se pudo crear el índice en {}", dir_indice.display()))?;
    tokens::registrar(&indice);
    let mut escritor = indice.writer::<TantivyDocument>(100_000_000)?;

    let mut informe = Informe::default();
    for (maquina, pdf) in buscar_pdfs(datos)? {
        let archivo = ruta_relativa(&datos.join(&maquina), &pdf);
        let paginas = match extract::paginas(&pdf) {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!("{}: {e:#}", pdf.display());
                informe.errores.push((pdf, format!("{e:#}")));
                continue;
            }
        };
        informe.pdfs += 1;
        for (i, texto) in paginas.iter().enumerate() {
            let numero = i as u64 + 1;
            if extract::sin_texto(texto) {
                informe.sin_texto.push(Pagina {
                    maquina: maquina.clone(),
                    archivo: archivo.clone(),
                    pagina: numero,
                });
            }
            let mut doc = TantivyDocument::default();
            doc.add_text(c.maquina, &maquina);
            doc.add_text(c.archivo, &archivo);
            doc.add_u64(c.pagina, numero);
            doc.add_text(c.texto, texto);
            escritor.add_document(doc)?;
            informe.paginas += 1;
        }
        tracing::info!("{maquina}/{archivo}: {} páginas", paginas.len());
    }
    escritor.commit()?;
    escritor.wait_merging_threads()?;
    Ok(informe)
}

/// Solo se borra una carpeta vacía o que ya sea un índice de tantivy.
fn preparar_carpeta(dir: &Path) -> Result<()> {
    if dir.exists() {
        let vacia = fs::read_dir(dir)?.next().is_none();
        if !vacia && !dir.join("meta.json").is_file() {
            bail!(
                "{} no está vacía y no parece un índice; no la borro",
                dir.display()
            );
        }
        fs::remove_dir_all(dir).with_context(|| format!("no se pudo borrar {}", dir.display()))?;
    }
    fs::create_dir_all(dir).with_context(|| format!("no se pudo crear {}", dir.display()))
}

/// (máquina, ruta del PDF), ordenados. Máquina = subcarpeta directa de `datos`.
fn buscar_pdfs(datos: &Path) -> Result<Vec<(String, PathBuf)>> {
    let mut salida = Vec::new();
    for entrada in leer_ordenado(datos)? {
        let nombre = entrada
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if nombre.starts_with('.') || !entrada.is_dir() {
            continue;
        }
        let mut pdfs = Vec::new();
        recoger_pdfs(&entrada, &mut pdfs)?;
        salida.extend(pdfs.into_iter().map(|p| (nombre.clone(), p)));
    }
    Ok(salida)
}

fn recoger_pdfs(dir: &Path, pdfs: &mut Vec<PathBuf>) -> Result<()> {
    for ruta in leer_ordenado(dir)? {
        if ruta
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with('.'))
        {
            continue;
        }
        if ruta.is_dir() {
            recoger_pdfs(&ruta, pdfs)?;
        } else if ruta
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
        {
            pdfs.push(ruta);
        }
    }
    Ok(())
}

fn leer_ordenado(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut rutas = fs::read_dir(dir)
        .with_context(|| format!("no se pudo leer {}", dir.display()))?
        .map(|e| e.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()?;
    rutas.sort();
    Ok(rutas)
}

fn ruta_relativa(base: &Path, ruta: &Path) -> String {
    let rel = ruta.strip_prefix(base).unwrap_or(ruta);
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Ejecuta el subcomando `index` e imprime el informe.
pub fn ejecutar(datos: &Path, dir_indice: &Path) -> Result<()> {
    let informe = indexar(datos, dir_indice)?;
    println!(
        "Indexados {} PDF, {} páginas en {}",
        informe.pdfs,
        informe.paginas,
        dir_indice.display()
    );
    if informe.sin_texto.is_empty() {
        println!("Todas las páginas tienen texto.");
    } else {
        println!(
            "\nPáginas sin texto ({}), probablemente escaneadas:",
            informe.sin_texto.len()
        );
        for p in &informe.sin_texto {
            println!("  {}  {}  pág. {}", p.maquina, p.archivo, p.pagina);
        }
    }
    if !informe.errores.is_empty() {
        println!("\nPDF que no se pudieron leer ({}):", informe.errores.len());
        for (ruta, error) in &informe.errores {
            println!("  {}: {error}", ruta.display());
        }
    }
    Ok(())
}
