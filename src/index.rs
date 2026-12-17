//! Indexado: un documento por página de PDF (máquina, archivo, página,
//! título de la hoja, tipo y texto), uno por fila de hoja de cálculo, uno por
//! nota de cada `ficha.md` y uno por ficha con los alias de la máquina.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{Context, Result, bail};
use tantivy::schema::{
    FAST, Field, INDEXED, IndexRecordOption, STORED, STRING, Schema, TextFieldIndexing, TextOptions,
};
use tantivy::{Index, TantivyDocument};

use crate::cruzadas::{self, Marca, PaginaCajas};
use crate::ficha::{self, Ficha};
use crate::hojas::Hojas;
use crate::ocr::{self, Ocr};
use crate::tablas::{self, Hoja};
use crate::tipos::{self, Tipo};
use crate::{extract, tokens};

/// Campos del índice.
pub struct Campos {
    /// Qué es el documento: `CLASE_PAGINA`, `CLASE_LECTURA`, `CLASE_NOTA`,
    /// `CLASE_FICHA`, `CLASE_FILA`, `CLASE_PDF` o `CLASE_TABLA`.
    pub clase: Field,
    /// Nombre de la carpeta y alias de la ficha, troceados para buscarlos
    /// (`prensa 15`, `P15`). El primero es siempre la carpeta.
    pub maquina: Field,
    /// Nombre de la carpeta tal cual, para filtrar por máquina.
    pub carpeta: Field,
    /// Dónde está: cada carpeta que lo contiene y el propio PDF, con su ruta
    /// entera (`prensa15`, `prensa15/puller`, `prensa15/puller/electrico.pdf`).
    /// Para buscar dentro de una carpeta o de un PDF.
    pub dentro: Field,
    /// Nombres de las subcarpetas que lo contienen, troceados como `maquina`
    /// (`puller Y12`). Sin `lectura/`, que no es una parte de la máquina.
    pub subcarpetas: Field,
    /// Alias de la máquina (solo en el documento de la ficha).
    pub alias: Field,
    pub archivo: Field,
    /// Página del PDF, número de la nota en la ficha o de la fila en su hoja
    /// de cálculo, o cuántas páginas o filas tiene (`CLASE_PDF`, `CLASE_TABLA`).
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
    /// Número de hoja del cajetín (`Page 127`), si se ha leído.
    pub hoja: Field,
    /// Marcas de referencia cruzada de la página, en JSON (`cruzadas::Marca`).
    pub cruzadas: Field,
    /// Referencias que tienen en otra página una marca que lleva a esta, una
    /// vez por cada página de origen (la bobina de -KM1 la recibe de cada
    /// hoja con un contacto): pesa al buscar esa referencia.
    pub apuntada: Field,
    /// Texto de las páginas de los documentos de funcionamiento. Aparte de
    /// `texto`: no cuenta para las erratas ni para la nota de los esquemas.
    pub lectura: Field,
    /// Celdas de una fila de hoja de cálculo. Aparte de `texto`: son miles
    /// de textos muy cortos y cambiarían la nota de los esquemas.
    pub celdas: Field,
    /// Nombre de la hoja de cálculo y cabeceras de las columnas de la fila.
    /// Como el nombre de la máquina: valen, pero algo tiene que estar en la
    /// fila (`descripción` no da todas).
    pub cabeceras: Field,
    /// La fila como se enseña, en JSON (`FilaGuardada`).
    pub fila: Field,
}

/// Fila de una hoja de cálculo tal como se guarda para enseñarla.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FilaGuardada {
    pub hoja: String,
    /// Cabecera de la columna (o vacía) y texto de cada celda escrita.
    pub celdas: Vec<(String, String)>,
}

/// Nombre del campo `lista` (campo rápido, se lee por nombre).
pub const CAMPO_LISTA: &str = "lista";
/// Una página de un PDF.
pub const CLASE_PAGINA: &str = "pagina";
/// Un punto de la lista de averías o notas de una ficha.
pub const CLASE_NOTA: &str = "nota";
/// La ficha de una máquina (alias); no sale en las búsquedas.
pub const CLASE_FICHA: &str = "ficha";
/// Un PDF entero, para listar las carpetas sin leer todas sus páginas; no
/// sale en las búsquedas.
pub const CLASE_PDF: &str = "pdf";
/// Una fila de una hoja de cálculo.
pub const CLASE_FILA: &str = "fila";
/// Una hoja de cálculo entera, para listar las carpetas (como `CLASE_PDF`).
pub const CLASE_TABLA: &str = "tabla";
/// Una página de un documento de funcionamiento (PDF de una carpeta
/// `lectura/`): solo se encuentra por los elementos (`Y12`, `-KM3`), no por
/// palabras, salvo que se busque dentro de esa carpeta o de ese PDF.
pub const CLASE_LECTURA: &str = "lectura";
/// Nombres de las subcarpetas con los documentos de funcionamiento (sin
/// distinguir mayúsculas).
pub const CARPETAS_LECTURA: [&str; 2] = ["lectura", "lecturas"];

/// Carpetas de la ruta de un archivo (todo menos su nombre).
pub(crate) fn carpetas_de(archivo: &str) -> impl Iterator<Item = &str> {
    archivo
        .rsplit_once('/')
        .map_or("", |(carpetas, _)| carpetas)
        .split('/')
        .filter(|c| !c.is_empty())
}

pub(crate) fn es_carpeta_lectura(carpeta: &str) -> bool {
    CARPETAS_LECTURA
        .iter()
        .any(|c| carpeta.eq_ignore_ascii_case(c))
}

/// ¿Es el archivo (ruta dentro de la carpeta de la máquina, con `/`) un
/// documento de funcionamiento? Está en `lectura/` o `lecturas/`, a
/// cualquier nivel (`puller/lectura/x.pdf`).
pub fn es_lectura(archivo: &str) -> bool {
    carpetas_de(archivo).any(es_carpeta_lectura)
}

/// La máquina, cada subcarpeta y el propio archivo, con su ruta entera.
fn rutas_de(maquina: &str, archivo: &str) -> Vec<String> {
    let mut ruta = maquina.to_string();
    let mut rutas = vec![ruta.clone()];
    for parte in archivo.split('/') {
        ruta.push('/');
        ruta.push_str(parte);
        rutas.push(ruta.clone());
    }
    rutas
}

/// Apunta en un documento de qué PDF es y en qué carpetas está.
fn poner_rutas(doc: &mut TantivyDocument, c: &Campos, maquina: &str, archivo: &str) {
    doc.add_text(c.carpeta, maquina);
    doc.add_text(c.archivo, archivo);
    for ruta in rutas_de(maquina, archivo) {
        doc.add_text(c.dentro, ruta);
    }
    for carpeta in carpetas_de(archivo).filter(|c| !es_carpeta_lectura(c)) {
        doc.add_text(c.subcarpetas, carpeta);
    }
}

/// Documento que representa al archivo entero (`CLASE_PDF` o `CLASE_TABLA`),
/// con su número de páginas o de filas.
fn doc_archivo(
    c: &Campos,
    clase: &str,
    maquina: &str,
    archivo: &str,
    paginas: usize,
    tipo: Option<Tipo>,
) -> TantivyDocument {
    let mut doc = TantivyDocument::default();
    doc.add_text(c.clase, clase);
    doc.add_text(c.carpeta, maquina);
    doc.add_text(c.archivo, archivo);
    for ruta in rutas_de(maquina, archivo) {
        doc.add_text(c.dentro, ruta);
    }
    doc.add_u64(c.pagina, paginas as u64);
    if let Some(t) = tipo {
        doc.add_text(c.tipo, t.clave());
    }
    doc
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
        clase: s.add_text_field("clase", STRING | STORED),
        maquina: s.add_text_field("maquina", con_tokenizador(tokens::MAQUINA)),
        carpeta: s.add_text_field("carpeta", STRING | STORED),
        dentro: s.add_text_field("dentro", STRING),
        subcarpetas: s.add_text_field("subcarpetas", con_tokenizador(tokens::MAQUINA)),
        alias: s.add_text_field("alias", STORED),
        archivo: s.add_text_field("archivo", STRING | STORED),
        pagina: s.add_u64_field("pagina", INDEXED | STORED),
        titulo: s.add_text_field("titulo", con_tokenizador(tokens::TEXTO)),
        tipo: s.add_text_field("tipo", STRING | STORED),
        lista: s.add_u64_field(CAMPO_LISTA, FAST),
        ocr: s.add_u64_field("ocr", STORED),
        texto: s.add_text_field("texto", con_tokenizador(tokens::TEXTO)),
        hoja: s.add_u64_field("hoja", INDEXED | STORED),
        cruzadas: s.add_text_field("cruzadas", STORED),
        apuntada: s.add_text_field(
            "apuntada",
            TextOptions::default().set_indexing_options(
                // Sin normas de longitud: cuenta cuántas páginas llevan aquí,
                // no qué parte del campo es (si no, 2 de 2 ≈ 1 de 1)
                TextFieldIndexing::default()
                    .set_tokenizer(tokens::TEXTO)
                    .set_index_option(IndexRecordOption::WithFreqs)
                    .set_fieldnorms(false),
            ),
        ),
        lectura: s.add_text_field("lectura", con_tokenizador(tokens::TEXTO)),
        celdas: s.add_text_field("celdas", con_tokenizador(tokens::TEXTO)),
        cabeceras: s.add_text_field("cabeceras", con_tokenizador(tokens::TEXTO)),
        fila: s.add_text_field("fila", STORED),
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

/// Cómo han salido las referencias cruzadas de un PDF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CruzadasPdf {
    pub maquina: String,
    pub archivo: String,
    pub paginas: usize,
    /// Páginas con número de hoja leído del cajetín.
    pub con_hoja: usize,
    pub marcas: usize,
    /// Marcas que llevan a una página del PDF.
    pub con_destino: usize,
    /// Marcas sin ninguna referencia cerca (llevan a su hoja igualmente).
    pub sin_referencia: usize,
    /// Números de hoja que salen en más de una página (se salta a la primera).
    pub hojas_repetidas: Vec<u64>,
}

/// Documento de funcionamiento indexado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LecturaPdf {
    pub maquina: String,
    pub archivo: String,
    pub paginas: usize,
}

/// Hoja de cálculo indexada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TablaLeida {
    pub maquina: String,
    pub archivo: String,
    /// Cada hoja y cuántas filas se pueden buscar (sin las cabeceras).
    pub hojas: Vec<(String, usize)>,
}

#[derive(Debug, Default)]
pub struct Informe {
    /// Hojas de cálculo (no cuentan en `pdfs` ni en `paginas`).
    pub tablas: Vec<TablaLeida>,
    /// Documentos de funcionamiento (`lectura/`), contados también en
    /// `pdfs` y `paginas`.
    pub lectura: Vec<LecturaPdf>,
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
    /// Referencias cruzadas de cada PDF que tiene marcas o números de hoja.
    pub cruzadas: Vec<CruzadasPdf>,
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
    for DeMaquina {
        nombre: maquina,
        carpeta,
        pdfs,
        tablas,
    } in buscar_maquinas(datos)?
    {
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
        for tabla in tablas {
            let archivo = ruta_relativa(&carpeta, &tabla);
            let hojas = match tablas::leer(&tabla) {
                Ok(h) => h,
                Err(e) => {
                    tracing::warn!("{}: {e:#}", tabla.display());
                    informe.errores.push((tabla, format!("{e:#}")));
                    continue;
                }
            };
            let nombres: Vec<&str> = nombres_maquina().collect();
            let filas = indexar_tabla(&escritor, &c, &nombres, &archivo, &hojas)?;
            let total = filas.iter().map(|(_, n)| n).sum();
            escritor.add_document(doc_archivo(
                &c,
                CLASE_TABLA,
                &maquina,
                &archivo,
                total,
                None,
            ))?;
            tracing::info!("{maquina}/{archivo}: {total} filas");
            informe.tablas.push(TablaLeida {
                maquina: maquina.clone(),
                archivo,
                hojas: filas,
            });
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
            let mut leidas = HashMap::new();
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
            if es_lectura(&archivo) {
                // Sin tipo, cajetín ni referencias cruzadas: no es un esquema
                for (i, texto) in textos.iter().copied().enumerate() {
                    let numero = i as u64 + 1;
                    let pagina = Pagina {
                        maquina: maquina.clone(),
                        archivo: archivo.clone(),
                        pagina: numero,
                    };
                    let por_ocr = leidas.contains_key(&numero);
                    if por_ocr {
                        informe.ocr.push(pagina);
                    } else if extract::sin_texto(texto) {
                        informe.sin_texto.push(pagina);
                    }
                    let mut doc = TantivyDocument::default();
                    doc.add_text(c.clase, CLASE_LECTURA);
                    for nombre in nombres_maquina() {
                        doc.add_text(c.maquina, nombre);
                    }
                    poner_rutas(&mut doc, &c, &maquina, &archivo);
                    doc.add_u64(c.pagina, numero);
                    doc.add_u64(c.lista, 0);
                    doc.add_u64(c.ocr, u64::from(por_ocr));
                    doc.add_text(c.lectura, texto);
                    escritor.add_document(doc)?;
                    informe.paginas += 1;
                }
                escritor.add_document(doc_archivo(
                    &c,
                    CLASE_PDF,
                    &maquina,
                    &archivo,
                    textos.len(),
                    None,
                ))?;
                informe.lectura.push(LecturaPdf {
                    maquina: maquina.clone(),
                    archivo,
                    paginas: textos.len(),
                });
                tracing::info!("{maquina}: funcionamiento, {} páginas", paginas.len());
                continue;
            }
            let tipo = decidir_tipo(&maquina, &archivo, ficha.as_ref(), &textos, &mut informe);
            escritor.add_document(doc_archivo(
                &c,
                CLASE_PDF,
                &maquina,
                &archivo,
                textos.len(),
                tipo,
            ))?;
            let cajas = cajas_de(&pdf, paginas.len(), &leidas, ocr);
            let saltos = resolver_cruzadas(&cajas, hojas);
            if saltos.informe.marcas > 0 || saltos.informe.con_hoja > 0 {
                informe.cruzadas.push(CruzadasPdf {
                    maquina: maquina.clone(),
                    archivo: archivo.clone(),
                    ..saltos.informe.clone()
                });
            }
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
                poner_rutas(&mut doc, &c, &maquina, &archivo);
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
                if let Some(h) = saltos.hojas[i] {
                    doc.add_u64(c.hoja, h);
                }
                if !saltos.marcas[i].is_empty() {
                    doc.add_text(c.cruzadas, serde_json::to_string(&saltos.marcas[i])?);
                }
                if !saltos.apuntadas[i].is_empty() {
                    doc.add_text(c.apuntada, saltos.apuntadas[i].join("\n"));
                }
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

/// Un documento por fila de una hoja de cálculo, menos las cabeceras, que van
/// con cada fila. `nombres`: la carpeta de la máquina y sus alias. Devuelve
/// cada hoja con las filas que se pueden buscar.
fn indexar_tabla(
    escritor: &tantivy::IndexWriter,
    c: &Campos,
    nombres: &[&str],
    archivo: &str,
    hojas: &[Hoja],
) -> Result<Vec<(String, usize)>> {
    let mut filas = Vec::with_capacity(hojas.len());
    for hoja in hojas {
        let mut cuantas = 0;
        for fila in hoja.filas.iter().filter(|f| !f.cabecera) {
            let celdas = hoja.celdas_con_cabecera(fila);
            let mut doc = TantivyDocument::default();
            doc.add_text(c.clase, CLASE_FILA);
            for nombre in nombres {
                doc.add_text(c.maquina, nombre);
            }
            poner_rutas(&mut doc, c, nombres[0], archivo);
            doc.add_u64(c.pagina, fila.n);
            doc.add_u64(c.lista, 0);
            doc.add_u64(c.ocr, 0);
            // Cada celda en su línea: no se juntan las referencias de dos
            let textos: Vec<&str> = celdas.iter().map(|(_, v)| *v).collect();
            doc.add_text(c.celdas, textos.join("\n"));
            doc.add_text(c.cabeceras, &hoja.nombre);
            for (cabecera, _) in celdas.iter().filter(|(c, _)| !c.is_empty()) {
                doc.add_text(c.cabeceras, cabecera);
            }
            let guardada = FilaGuardada {
                hoja: hoja.nombre.clone(),
                celdas: celdas
                    .into_iter()
                    .map(|(c, v)| (c.to_string(), v.to_string()))
                    .collect(),
            };
            doc.add_text(c.fila, serde_json::to_string(&guardada)?);
            escritor.add_document(doc)?;
            cuantas += 1;
        }
        filas.push((hoja.nombre.clone(), cuantas));
    }
    Ok(filas)
}

/// Palabras con su posición de cada página de un PDF: las de `pdftotext
/// -bbox` y, en las páginas leídas con OCR, las del OCR (ya en la caché).
/// Si no se pueden leer, páginas vacías: el PDF se indexa sin saltos.
fn cajas_de(
    pdf: &Path,
    n: usize,
    leidas: &HashMap<u64, String>,
    ocr: Option<&Ocr>,
) -> Vec<PaginaCajas> {
    let mut cajas = match cruzadas::leer_pdf(pdf) {
        Ok(c) if c.len() == n => c,
        Ok(c) => {
            tracing::warn!(
                "{}: pdftotext -bbox da {} páginas y el texto {n}; sin referencias cruzadas",
                pdf.display(),
                c.len()
            );
            vec![PaginaCajas::default(); n]
        }
        Err(e) => {
            tracing::warn!("{}: {e:#}; sin referencias cruzadas", pdf.display());
            vec![PaginaCajas::default(); n]
        }
    };
    if let Some(ocr) = ocr {
        for &numero in leidas.keys() {
            let Some(c) = cajas.get_mut(numero as usize - 1) else {
                continue;
            };
            match ocr.pagina(pdf, numero) {
                Ok(p) => {
                    // Sin tamaño (no se pudo leer), uno cualquiera: las
                    // distancias se miden en altos de letra
                    let (ancho, alto) = if c.ancho > 0.0 {
                        (c.ancho, c.alto)
                    } else {
                        (1000.0, 1000.0)
                    };
                    *c = PaginaCajas::desde_ocr(ancho, alto, &p.palabras);
                }
                Err(e) => tracing::warn!("OCR {} pág. {numero}: {e:#}", pdf.display()),
            }
        }
    }
    cajas
}

/// Referencias cruzadas de un PDF, página a página.
struct Saltos {
    /// Número de hoja de cada página.
    hojas: Vec<Option<u64>>,
    /// Marcas de cada página, con su destino ya resuelto.
    marcas: Vec<Vec<Marca>>,
    /// Referencias con marcas que llevan a cada página (ver `Campos::apuntada`).
    apuntadas: Vec<Vec<String>>,
    /// Recuento (sin máquina ni archivo).
    informe: CruzadasPdf,
}

fn resolver_cruzadas(cajas: &[PaginaCajas], hojas: &Hojas) -> Saltos {
    let n = cajas.len();
    let numeros: Vec<Option<u64>> = cajas.iter().map(|c| hojas.numero(c)).collect();
    let mut vistas = BTreeSet::new();
    let repetidas: BTreeSet<u64> = numeros
        .iter()
        .flatten()
        .filter(|h| !vistas.insert(**h))
        .copied()
        .collect();
    // Se salta a la primera página con ese número: recorriendo al revés,
    // la primera es la última que se mete y se queda.
    let pagina_de_hoja: HashMap<u64, u64> = numeros
        .iter()
        .enumerate()
        .rev()
        .filter_map(|(i, h)| h.map(|h| (h, i as u64 + 1)))
        .collect();
    let mut marcas: Vec<Vec<Marca>> = cajas.iter().map(cruzadas::marcas).collect();
    // (destino, origen, referencia): una vez por página de origen
    let mut llegadas: BTreeSet<(u64, u64, String)> = BTreeSet::new();
    let mut informe = CruzadasPdf {
        maquina: String::new(),
        archivo: String::new(),
        paginas: n,
        con_hoja: numeros.iter().flatten().count(),
        marcas: 0,
        con_destino: 0,
        sin_referencia: 0,
        hojas_repetidas: repetidas.into_iter().collect(),
    };
    for (i, ms) in marcas.iter_mut().enumerate() {
        let origen = i as u64 + 1;
        for m in ms {
            m.destino = pagina_de_hoja.get(&m.hoja).copied();
            informe.marcas += 1;
            informe.con_destino += usize::from(m.destino.is_some());
            informe.sin_referencia += usize::from(m.referencia.is_empty());
            if let Some(d) = m.destino
                && d != origen
                && !m.referencia.is_empty()
            {
                llegadas.insert((d, origen, m.referencia.clone()));
            }
        }
    }
    let mut apuntadas = vec![Vec::new(); n];
    for (d, _, r) in llegadas {
        apuntadas[d as usize - 1].push(r);
    }
    Saltos {
        hojas: numeros,
        marcas,
        apuntadas,
        informe,
    }
}

/// Tipo de un PDF: el de la ficha, si no el del nombre, si no el de su
/// carpeta (`variadores/`: manual) y si no el del contenido. Lo apunta en el
/// informe con el motivo.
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
    if let Some((t, carpeta)) = tipos::por_carpeta(carpetas_de(archivo)) {
        return apuntar(Some(t), format!("carpeta {carpeta}/"));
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
        // Es de la máquina entera, no de una subcarpeta
        doc.add_text(c.dentro, maquina);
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

/// Una máquina y sus archivos, ordenados.
struct DeMaquina {
    nombre: String,
    carpeta: PathBuf,
    pdfs: Vec<PathBuf>,
    tablas: Vec<PathBuf>,
}

/// Máquinas, ordenadas. Máquina = subcarpeta directa de `datos`.
fn buscar_maquinas(datos: &Path) -> Result<Vec<DeMaquina>> {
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
        let mut maquina = DeMaquina {
            nombre,
            carpeta: entrada.clone(),
            pdfs: Vec::new(),
            tablas: Vec::new(),
        };
        recoger_archivos(&entrada, &mut maquina)?;
        salida.push(maquina);
    }
    Ok(salida)
}

fn recoger_archivos(dir: &Path, maquina: &mut DeMaquina) -> Result<()> {
    for ruta in leer_ordenado(dir)? {
        let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
        // `~$tabla.xlsx`: el que deja Excel mientras la tiene abierta
        if nombre.starts_with('.') || nombre.starts_with("~$") {
            continue;
        }
        if ruta.is_dir() {
            recoger_archivos(&ruta, maquina)?;
        } else if tablas::es_tabla(&nombre) {
            maquina.tablas.push(ruta);
        } else if ruta
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
        {
            maquina.pdfs.push(ruta);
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

/// Líneas del informe de `index` sobre las hojas de cálculo:
/// `prensa15  leyenda.xlsx  Válvulas: 23 filas; Notas: vacía`.
pub fn lineas_tablas(tablas: &[TablaLeida]) -> Vec<String> {
    tablas
        .iter()
        .map(|t| {
            let hojas: Vec<String> = t
                .hojas
                .iter()
                .map(|(nombre, filas)| match filas {
                    0 => format!("{nombre}: vacía"),
                    1 => format!("{nombre}: 1 fila"),
                    n => format!("{nombre}: {n} filas"),
                })
                .collect();
            let hojas = if hojas.is_empty() {
                "sin hojas con celdas".to_string()
            } else {
                hojas.join("; ")
            };
            format!("  {}  {}  {hojas}", t.maquina, t.archivo)
        })
        .collect()
}

/// Líneas del informe de `index` sobre las referencias cruzadas.
pub fn lineas_cruzadas(pdfs: &[CruzadasPdf]) -> Vec<String> {
    let mut lineas = Vec::new();
    for c in pdfs {
        let mut l = format!("  {}  {}  ", c.maquina, c.archivo);
        if c.marcas == 0 {
            l.push_str("sin marcas");
        } else {
            l.push_str(&format!("{} marcas, {} con salto", c.marcas, c.con_destino));
            let a_ninguna = c.marcas - c.con_destino;
            if a_ninguna > 0 && c.con_hoja > 0 {
                l.push_str(&format!(", {a_ninguna} a hojas que no están en el PDF"));
            }
            if c.sin_referencia > 0 {
                l.push_str(&format!(", {} sin referencia al lado", c.sin_referencia));
            }
        }
        l.push_str(&format!(
            "; nº de hoja en {} de {} páginas",
            c.con_hoja, c.paginas
        ));
        lineas.push(l);
        if c.con_hoja == 0 && c.marcas > 0 {
            lineas.push(
                "    no se ha leído ningún número de hoja en el cajetín: las marcas no llevan \
                 a ninguna parte (etiquetas en hojas.txt, sección [numero])"
                    .to_string(),
            );
        }
        if !c.hojas_repetidas.is_empty() {
            let hojas: Vec<String> = c.hojas_repetidas.iter().map(u64::to_string).collect();
            lineas.push(format!(
                "    hojas repetidas (se salta a la primera): {}",
                hojas.join(", ")
            ));
        }
    }
    lineas
}

fn imprimir_cruzadas(pdfs: &[CruzadasPdf]) {
    if pdfs.is_empty() {
        println!("\nReferencias cruzadas (/hoja.columna): ninguna marca ni número de hoja.");
        return;
    }
    println!("\nReferencias cruzadas (/hoja.columna):");
    for l in lineas_cruzadas(pdfs) {
        println!("{l}");
    }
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
    if !informe.lectura.is_empty() {
        println!(
            "\nDocumentos de funcionamiento (lectura/ o lecturas/; se buscan solo por \
             elementos: Y12, -KM3…):"
        );
        for l in &informe.lectura {
            let pags = if l.paginas == 1 { "pág." } else { "págs." };
            println!("  {}  {}  {} {pags}", l.maquina, l.archivo, l.paginas);
        }
    }
    if !informe.tablas.is_empty() {
        println!("\nHojas de cálculo (cada fila es un resultado):");
        for l in lineas_tablas(&informe.tablas) {
            println!("{l}");
        }
    }
    imprimir_cruzadas(&informe.cruzadas);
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
        println!(
            "\nArchivos que no se pudieron leer ({}):",
            informe.errores.len()
        );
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
    fn documentos_de_funcionamiento_por_carpeta() {
        assert!(es_lectura("lectura/funcionamiento.pdf"));
        assert!(es_lectura("Lectura/seguridades.pdf"));
        assert!(es_lectura("LECTURA/sub/otro.pdf"));
        assert!(!es_lectura("lectura.pdf"));
        assert!(!es_lectura("electrico.pdf"));
        assert!(es_lectura("puller/lectura/x.pdf"));
        assert!(!es_lectura("puller/lectura.pdf"));
        assert!(es_lectura("lecturas/x.pdf"));
        assert!(es_lectura("Lecturas/x.pdf"));
        assert!(!es_lectura("lecturas-viejas/x.pdf"));
    }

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
