//! Indexado: un documento por página de PDF (máquina, archivo, página,
//! título de la hoja y texto).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{Context, Result, bail};
use tantivy::schema::{
    FAST, Field, INDEXED, IndexRecordOption, STORED, STRING, Schema, TextFieldIndexing, TextOptions,
};
use tantivy::{Index, TantivyDocument};

use crate::hojas::Hojas;
use crate::ocr::{self, Ocr};
use crate::{extract, tokens};

/// Campos del índice.
pub struct Campos {
    /// Nombre de la carpeta, troceado para buscarlo (`prensa 15`).
    pub maquina: Field,
    /// Nombre de la carpeta tal cual, para filtrar por máquina.
    pub carpeta: Field,
    pub archivo: Field,
    pub pagina: Field,
    /// Título de la hoja según el cajetín (puede faltar).
    pub titulo: Field,
    /// 1 si la hoja es una lista o índice (sale detrás de los esquemas).
    pub lista: Field,
    /// 1 si el texto se ha leído con OCR (página escaneada).
    pub ocr: Field,
    pub texto: Field,
}

/// Nombre del campo `lista` (campo rápido, se lee por nombre).
pub const CAMPO_LISTA: &str = "lista";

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
        carpeta: s.add_text_field("carpeta", STRING),
        archivo: s.add_text_field("archivo", STRING | STORED),
        pagina: s.add_u64_field("pagina", INDEXED | STORED),
        titulo: s.add_text_field("titulo", con_tokenizador(tokens::TEXTO)),
        lista: s.add_u64_field(CAMPO_LISTA, FAST),
        ocr: s.add_u64_field("ocr", STORED),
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
    /// Páginas con título de hoja sacado del cajetín.
    pub con_titulo: usize,
    /// De ellas, las que son listas o índices.
    pub listas: usize,
    /// Páginas escaneadas cuyo texto se ha leído con OCR.
    pub ocr: Vec<Pagina>,
    /// Páginas que siguen sin texto (escaneadas sin OCR o donde no leyó nada).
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

/// Borra y vuelve a crear el índice con la configuración de hojas por
/// defecto y sin OCR.
pub fn indexar(datos: &Path, dir_indice: &Path) -> Result<Informe> {
    indexar_con(datos, dir_indice, &Hojas::por_defecto(), None)
}

/// Borra y vuelve a crear el índice a partir de la carpeta de datos. Con
/// `ocr`, las páginas sin texto se leen con OCR.
pub fn indexar_con(
    datos: &Path,
    dir_indice: &Path,
    hojas: &Hojas,
    ocr: Option<&Ocr>,
) -> Result<Informe> {
    extract::comprobar_pdftotext()?;
    if !datos.is_dir() {
        bail!("no existe la carpeta de datos {}", datos.display());
    }
    // El índice nuevo se construye al lado y solo sustituye al viejo cuando
    // está completo: si se corta a medias (OCR largo, reinicio), el viejo sigue.
    comprobar_carpeta(dir_indice)?;
    let nuevo = carpeta_nueva(dir_indice);
    preparar_carpeta(&nuevo)?;
    let informe = construir(datos, &nuevo, hojas, ocr)?;
    if dir_indice.exists() {
        fs::remove_dir_all(dir_indice)
            .with_context(|| format!("no se pudo borrar {}", dir_indice.display()))?;
    }
    fs::rename(&nuevo, dir_indice).with_context(|| {
        format!(
            "no se pudo mover {} a {}",
            nuevo.display(),
            dir_indice.display()
        )
    })?;
    Ok(informe)
}

/// Carpeta donde se construye el índice nuevo: `indice.nuevo`, al lado.
fn carpeta_nueva(dir_indice: &Path) -> PathBuf {
    let mut nombre = dir_indice.file_name().unwrap_or_default().to_os_string();
    nombre.push(".nuevo");
    dir_indice.with_file_name(nombre)
}

fn construir(datos: &Path, dir_indice: &Path, hojas: &Hojas, ocr: Option<&Ocr>) -> Result<Informe> {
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
        let escaneadas: Vec<u64> = paginas
            .iter()
            .enumerate()
            .filter(|(_, t)| extract::sin_texto(t))
            .map(|(i, _)| i as u64 + 1)
            .collect();
        let mut leidas = std::collections::HashMap::new();
        if let (Some(ocr), false) = (ocr, escaneadas.is_empty()) {
            eprintln!(
                "OCR: {maquina}/{archivo}, {} páginas escaneadas…",
                escaneadas.len()
            );
            for (numero, res) in leer_escaneadas(ocr, &pdf, &escaneadas) {
                match res {
                    Ok(t) if !extract::sin_texto(&t) => {
                        leidas.insert(numero, t);
                    }
                    Ok(_) => {}
                    Err(e) => {
                        tracing::warn!("OCR {} pág. {numero}: {e:#}", pdf.display());
                        informe
                            .errores
                            .push((pdf.clone(), format!("OCR pág. {numero}: {e:#}")));
                    }
                }
            }
        }
        for (i, extraido) in paginas.iter().enumerate() {
            let numero = i as u64 + 1;
            let pagina = || Pagina {
                maquina: maquina.clone(),
                archivo: archivo.clone(),
                pagina: numero,
            };
            let por_ocr = leidas.get(&numero);
            let texto = por_ocr.unwrap_or(extraido);
            if por_ocr.is_some() {
                informe.ocr.push(pagina());
            } else if extract::sin_texto(texto) {
                informe.sin_texto.push(pagina());
            }
            let mut doc = TantivyDocument::default();
            doc.add_text(c.maquina, &maquina);
            doc.add_text(c.carpeta, &maquina);
            doc.add_text(c.archivo, &archivo);
            doc.add_u64(c.pagina, numero);
            let titulo = hojas.titulo(texto);
            let es_lista = titulo.as_deref().is_some_and(|t| hojas.es_lista(t));
            if let Some(t) = &titulo {
                doc.add_text(c.titulo, t);
                informe.con_titulo += 1;
            }
            informe.listas += usize::from(es_lista);
            doc.add_u64(c.lista, u64::from(es_lista));
            doc.add_u64(c.ocr, u64::from(por_ocr.is_some()));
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

/// Una línea por archivo con sus páginas en tramos:
/// `prensa15  planos.pdf  págs. 1-9, 12`.
fn agrupar(paginas: &[Pagina]) -> Vec<String> {
    let mut lineas = Vec::new();
    let mut i = 0;
    while i < paginas.len() {
        let p = &paginas[i];
        let mut tramos: Vec<(u64, u64)> = Vec::new();
        while i < paginas.len()
            && paginas[i].maquina == p.maquina
            && paginas[i].archivo == p.archivo
        {
            let n = paginas[i].pagina;
            match tramos.last_mut() {
                Some((_, fin)) if *fin + 1 == n => *fin = n,
                _ => tramos.push((n, n)),
            }
            i += 1;
        }
        let texto: Vec<String> = tramos
            .iter()
            .map(|&(a, b)| {
                if a == b {
                    a.to_string()
                } else {
                    format!("{a}-{b}")
                }
            })
            .collect();
        let pags = if tramos.len() == 1 && tramos[0].0 == tramos[0].1 {
            "pág."
        } else {
            "págs."
        };
        lineas.push(format!(
            "{}  {}  {pags} {}",
            p.maquina,
            p.archivo,
            texto.join(", ")
        ));
    }
    lineas
}

/// OCR de varias páginas a la vez (cada tesseract usa un hilo).
fn leer_escaneadas(ocr: &Ocr, pdf: &Path, numeros: &[u64]) -> Vec<(u64, Result<String>)> {
    let hilos = std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .min(numeros.len())
        .max(1);
    let siguiente = AtomicUsize::new(0);
    let resultados = Mutex::new(Vec::with_capacity(numeros.len()));
    std::thread::scope(|s| {
        for _ in 0..hilos {
            s.spawn(|| {
                while let Some(&n) = numeros.get(siguiente.fetch_add(1, Ordering::Relaxed)) {
                    let r = ocr.pagina(pdf, n).map(|p| p.texto_indice());
                    resultados.lock().expect("hilo de OCR").push((n, r));
                }
            });
        }
    });
    let mut r = resultados.into_inner().expect("hilo de OCR");
    r.sort_by_key(|(n, _)| *n);
    r
}

/// Solo se borra una carpeta vacía o que ya sea un índice de tantivy.
fn comprobar_carpeta(dir: &Path) -> Result<()> {
    if dir.exists() {
        let vacia = fs::read_dir(dir)?.next().is_none();
        if !vacia && !dir.join("meta.json").is_file() {
            bail!(
                "{} no está vacía y no parece un índice; no la borro",
                dir.display()
            );
        }
    }
    Ok(())
}

fn preparar_carpeta(dir: &Path) -> Result<()> {
    comprobar_carpeta(dir)?;
    if dir.exists() {
        // Un índice `.nuevo` a medias de una vez que se cortó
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
pub fn ejecutar(datos: &Path, dir_indice: &Path, con_ocr: bool) -> Result<()> {
    let (hojas, ruta_hojas) = Hojas::cargar()?;
    let ocr = if con_ocr {
        match Ocr::nuevo(&ocr::cache_por_defecto()) {
            Ok(o) => Some(o),
            Err(e) => {
                println!(
                    "Sin OCR ({e:#}): las páginas escaneadas no se podrán buscar.\n\
                     Para instalarlo:\n  {}\n",
                    ocr::COMO_INSTALAR
                );
                None
            }
        }
    } else {
        None
    };
    let informe = indexar_con(datos, dir_indice, &hojas, ocr.as_ref())?;
    println!(
        "Indexados {} PDF, {} páginas en {}",
        informe.pdfs,
        informe.paginas,
        dir_indice.display()
    );
    println!(
        "Títulos de hoja: {} páginas con título, {} de ellas listas o índices ({})",
        informe.con_titulo,
        informe.listas,
        ruta_hojas.map_or("configuración por defecto".into(), |r| r
            .display()
            .to_string())
    );
    if let Some(o) = &ocr {
        println!(
            "\nPáginas escaneadas leídas con OCR ({}, idiomas {}; caché en {}):",
            informe.ocr.len(),
            o.idiomas(),
            ocr::cache_por_defecto().display()
        );
        for linea in agrupar(&informe.ocr) {
            println!("  {linea}");
        }
    }
    if informe.sin_texto.is_empty() {
        println!("Todas las páginas tienen texto.");
    } else {
        println!(
            "\nPáginas sin texto ({}){}:",
            informe.sin_texto.len(),
            if ocr.is_some() {
                ", ni siquiera con OCR"
            } else {
                ", probablemente escaneadas"
            }
        );
        for linea in agrupar(&informe.sin_texto) {
            println!("  {linea}");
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agrupa_paginas_en_tramos() {
        let p = |m: &str, a: &str, n| Pagina {
            maquina: m.into(),
            archivo: a.into(),
            pagina: n,
        };
        let lista = [
            p("m", "a.pdf", 1),
            p("m", "a.pdf", 2),
            p("m", "a.pdf", 3),
            p("m", "a.pdf", 7),
            p("m", "b.pdf", 2),
        ];
        assert_eq!(
            agrupar(&lista),
            ["m  a.pdf  págs. 1-3, 7", "m  b.pdf  pág. 2"]
        );
        assert!(agrupar(&[]).is_empty());
    }
}
