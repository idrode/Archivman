//! Indexado: un documento por página de PDF (máquina, archivo, página,
//! título de la hoja, tipo y texto), uno por nota de cada `ficha.md` y uno
//! por ficha con los alias de la máquina.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{Context, Result, bail};
use tantivy::schema::{
    FAST, Field, INDEXED, IndexRecordOption, STORED, STRING, Schema, TextFieldIndexing, TextOptions,
};
use tantivy::{Index, TantivyDocument};

use crate::ficha::{self, Ficha};
use crate::hojas::Hojas;
use crate::ocr::{self, Ocr};
use crate::tipos::{self, Tipo};
use crate::{extract, tokens};

/// Campos del índice.
pub struct Campos {
    /// Qué es el documento: `CLASE_PAGINA`, `CLASE_NOTA` o `CLASE_FICHA`.
    pub clase: Field,
    /// Nombre de la carpeta y alias de la ficha, troceados para buscarlos
    /// (`prensa 15`, `P15`). El primero es siempre la carpeta.
    pub maquina: Field,
    /// Nombre de la carpeta tal cual, para filtrar por máquina.
    pub carpeta: Field,
    /// Alias de la máquina (solo en el documento de la ficha).
    pub alias: Field,
    pub archivo: Field,
    /// Página del PDF, o número de la nota en la ficha.
    pub pagina: Field,
    /// Título de la hoja según el cajetín, o sección de la nota (puede faltar).
    pub titulo: Field,
    /// Clave del tipo del PDF (`electrico`...); falta si no se sabe.
    pub tipo: Field,
    /// 1 si la hoja es una lista o índice (sale detrás de los esquemas).
    pub lista: Field,
    /// 1 si el texto se ha leído con OCR (página escaneada).
    pub ocr: Field,
    pub texto: Field,
}

/// Nombre del campo `lista` (campo rápido, se lee por nombre).
pub const CAMPO_LISTA: &str = "lista";
/// Una página de un PDF.
pub const CLASE_PAGINA: &str = "pagina";
/// Un punto de la lista de averías o notas de una ficha.
pub const CLASE_NOTA: &str = "nota";
/// La ficha de una máquina (alias); no sale en las búsquedas.
pub const CLASE_FICHA: &str = "ficha";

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
        clase: s.add_text_field("clase", STRING | STORED),
        maquina: s.add_text_field("maquina", con_tokenizador(tokens::MAQUINA)),
        carpeta: s.add_text_field("carpeta", STRING | STORED),
        alias: s.add_text_field("alias", STORED),
        archivo: s.add_text_field("archivo", STRING | STORED),
        pagina: s.add_u64_field("pagina", INDEXED | STORED),
        titulo: s.add_text_field("titulo", con_tokenizador(tokens::TEXTO)),
        tipo: s.add_text_field("tipo", STRING | STORED),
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

/// Tipo que se le ha puesto a un PDF y por qué.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TipoPdf {
    pub maquina: String,
    pub archivo: String,
    pub tipo: Option<Tipo>,
    /// `ficha`, `nombre`, `contenido: «esquema electrico» ×3...` o por qué no.
    pub motivo: String,
}

/// Ficha leída de una máquina.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FichaLeida {
    pub maquina: String,
    pub alias: usize,
    pub notas: usize,
}

#[derive(Debug, Default)]
pub struct Informe {
    pub pdfs: usize,
    pub paginas: usize,
    pub tipos: Vec<TipoPdf>,
    pub fichas: Vec<FichaLeida>,
    /// Cosas de las fichas que no se han entendido.
    pub avisos: Vec<String>,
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
    for (maquina, carpeta, pdfs) in buscar_maquinas(datos)? {
        let ficha = match Ficha::cargar(&carpeta) {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!("{e:#}");
                informe
                    .errores
                    .push((carpeta.join(ficha::NOMBRE), format!("{e:#}")));
                None
            }
        };
        let alias = ficha.as_ref().map_or(&[][..], |f| f.alias.as_slice());
        let nombres_maquina =
            || std::iter::once(maquina.as_str()).chain(alias.iter().map(String::as_str));
        if let Some(f) = &ficha {
            indexar_ficha(&escritor, &c, &maquina, f)?;
            informe.fichas.push(FichaLeida {
                maquina: maquina.clone(),
                alias: f.alias.len(),
                notas: f.notas.len(),
            });
            for (archivo, _) in &f.tipos {
                let existe = pdfs
                    .iter()
                    .any(|p| ficha::mismo_archivo(archivo, &ruta_relativa(&carpeta, p)));
                if !existe {
                    informe.avisos.push(format!(
                        "{maquina}/{}: «Tipo {archivo}»: no hay ningún PDF con ese nombre",
                        ficha::NOMBRE
                    ));
                }
            }
        }
        for pdf in pdfs {
            let archivo = ruta_relativa(&carpeta, &pdf);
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
            let textos: Vec<&str> = paginas
                .iter()
                .enumerate()
                .map(|(i, p)| leidas.get(&(i as u64 + 1)).unwrap_or(p).as_str())
                .collect();
            let tipo = decidir_tipo(&maquina, &archivo, ficha.as_ref(), &textos, &mut informe);
            for (i, texto) in textos.iter().copied().enumerate() {
                let numero = i as u64 + 1;
                let pagina = || Pagina {
                    maquina: maquina.clone(),
                    archivo: archivo.clone(),
                    pagina: numero,
                };
                let por_ocr = leidas.get(&numero);
                if por_ocr.is_some() {
                    informe.ocr.push(pagina());
                } else if extract::sin_texto(texto) {
                    informe.sin_texto.push(pagina());
                }
                let mut doc = TantivyDocument::default();
                doc.add_text(c.clase, CLASE_PAGINA);
                for nombre in nombres_maquina() {
                    doc.add_text(c.maquina, nombre);
                }
                doc.add_text(c.carpeta, &maquina);
                doc.add_text(c.archivo, &archivo);
                doc.add_u64(c.pagina, numero);
                if let Some(t) = tipo {
                    doc.add_text(c.tipo, t.clave());
                }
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
    }
    escritor.commit()?;
    escritor.wait_merging_threads()?;
    Ok(informe)
}

/// Tipo de un PDF: el de la ficha, si no el del nombre y si no el del
/// contenido. Lo apunta en el informe con el motivo.
fn decidir_tipo(
    maquina: &str,
    archivo: &str,
    ficha: Option<&Ficha>,
    paginas: &[&str],
    informe: &mut Informe,
) -> Option<Tipo> {
    let mut apuntar = |tipo: Option<Tipo>, motivo: String| {
        informe.tipos.push(TipoPdf {
            maquina: maquina.to_string(),
            archivo: archivo.to_string(),
            tipo,
            motivo,
        });
        tipo
    };
    if let Some(escrito) = ficha.and_then(|f| f.tipo_de(archivo)) {
        match Tipo::interpretar(escrito) {
            Some(t) => return apuntar(Some(t), "ficha".into()),
            None => informe.avisos.push(format!(
                "{maquina}/{}: tipo «{escrito}» para {archivo} no se entiende \
                 (eléctrico, hidráulico, neumático o manual)",
                ficha::NOMBRE
            )),
        }
    }
    if let Some(t) = tipos::por_nombre(archivo) {
        return apuntar(Some(t), "nombre".into());
    }
    if paginas.iter().all(|p| extract::sin_texto(p)) {
        return apuntar(None, "sin texto".into());
    }
    match tipos::por_contenido(paginas.iter().copied()) {
        Some((t, porque)) => apuntar(Some(t), format!("contenido: {porque}")),
        None => apuntar(None, "el contenido no lo deja claro".into()),
    }
}

/// Un documento por nota de la ficha y otro con los alias de la máquina.
fn indexar_ficha(
    escritor: &tantivy::IndexWriter,
    c: &Campos,
    maquina: &str,
    f: &Ficha,
) -> Result<()> {
    let base = |clase| {
        let mut doc = TantivyDocument::default();
        doc.add_text(c.clase, clase);
        doc.add_text(c.maquina, maquina);
        for a in &f.alias {
            doc.add_text(c.maquina, a);
        }
        doc.add_text(c.carpeta, maquina);
        doc.add_text(c.archivo, ficha::NOMBRE);
        doc
    };
    let mut doc = base(CLASE_FICHA);
    for a in &f.alias {
        doc.add_text(c.alias, a);
    }
    escritor.add_document(doc)?;
    for nota in &f.notas {
        let mut doc = base(CLASE_NOTA);
        doc.add_u64(c.pagina, nota.n);
        if let Some(s) = &nota.seccion {
            doc.add_text(c.titulo, s);
        }
        doc.add_u64(c.lista, 0);
        doc.add_u64(c.ocr, 0);
        doc.add_text(c.texto, &nota.texto);
        escritor.add_document(doc)?;
    }
    Ok(())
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

/// (máquina, su carpeta, sus PDFs), ordenados. Máquina = subcarpeta directa
/// de `datos`.
fn buscar_maquinas(datos: &Path) -> Result<Vec<(String, PathBuf, Vec<PathBuf>)>> {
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
        salida.push((nombre, entrada, pdfs));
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
    println!("\nTipo de cada PDF (se cambia en la ficha: «Tipo <archivo>: hidráulico»):");
    for t in &informe.tipos {
        println!(
            "  {}  {}  {}  ({})",
            t.maquina,
            t.archivo,
            t.tipo.map_or("sin tipo", Tipo::nombre),
            t.motivo
        );
    }
    if !informe.fichas.is_empty() {
        println!("\nFichas:");
        for f in &informe.fichas {
            println!("  {}  {} alias, {} notas", f.maquina, f.alias, f.notas);
        }
    }
    if !informe.avisos.is_empty() {
        println!("\nAvisos de las fichas ({}):", informe.avisos.len());
        for a in &informe.avisos {
            println!("  {a}");
        }
    }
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
