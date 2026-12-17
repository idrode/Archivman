//! Servidor web: página de búsqueda, API, PDFs y lector PDF.js.
//!
//! Seguridad:
//! - Solo escucha en 127.0.0.1; se expone con `tailscale serve`, nunca `funnel`.
//! - Solo sirve PDFs y hojas de cálculo que, resueltos de verdad (sin `..` ni
//!   enlaces), estén dentro de la carpeta de datos.
//! - Solo acepta Host local o de la tailnet (*.ts.net): evita DNS rebinding.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};
use axum::Router;
use axum::body::Body;
use axum::extract::{Path as RutaUrl, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::get;
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};
use tower::ServiceExt;
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{DefaultPredicate, NotForContentType, Predicate};
use tower_http::services::ServeFile;

use crate::ficha::{self, Bloque, Ficha};
use crate::ocr::{self, Ocr};
use crate::search::{self, Correccion, Maquina, Parcial, Resultado};
use crate::sinonimos::Sinonimos;
use crate::{tablas, tokens};

/// Solo se escucha en local; se expone con `tailscale serve`, nunca con `funnel`.
const DIRECCION: Ipv4Addr = Ipv4Addr::LOCALHOST;
const LIMITE_POR_DEFECTO: usize = 30;
const LIMITE_MAXIMO: usize = 200;
const VISOR: &str = "vendor/pdfjs/web/viewer.html";
const CSP: &str = "default-src 'self'; img-src 'self' data:; style-src 'self'; \
                   script-src 'self'; frame-ancestors 'none'; base-uri 'none'; \
                   form-action 'self'";
/// PDF.js es una versión fija (scripts/descargar-pdfjs.sh): el móvil lo
/// guarda una semana sin preguntar. Lo nuestro se revalida siempre (ETag).
const CACHE_VENDOR: &str = "public, max-age=604800";
const CACHE_PROPIO: &str = "no-cache";

/// Web y PDF.js, metidos en el binario al compilar.
#[derive(RustEmbed)]
#[folder = "web/"]
struct Web;

#[derive(Clone)]
pub struct Estado {
    datos: Arc<PathBuf>,
    indice: Arc<PathBuf>,
    /// Para leer de la caché de OCR dónde están las palabras (marcas en
    /// páginas escaneadas). None si no hay tesseract.
    ocr: Option<Arc<Ocr>>,
    sinonimos: Arc<Sinonimos>,
}

impl Estado {
    /// Con la caché de OCR por defecto, si tesseract está instalado, y los
    /// sinónimos del usuario o los de por defecto.
    pub fn new(datos: &Path, indice: &Path) -> Result<Self> {
        let datos = datos
            .canonicalize()
            .with_context(|| format!("no existe la carpeta de datos {}", datos.display()))?;
        let (sinonimos, _) = Sinonimos::cargar()?;
        Ok(Self {
            datos: Arc::new(datos),
            indice: Arc::new(indice.to_path_buf()),
            ocr: Ocr::nuevo(&ocr::cache_por_defecto()).ok().map(Arc::new),
            sinonimos: Arc::new(sinonimos),
        })
    }

    /// Cambia el OCR con el que se leen las marcas (otra caché, o ninguno).
    pub fn con_ocr(mut self, ocr: Option<Ocr>) -> Self {
        self.ocr = ocr.map(Arc::new);
        self
    }

    /// Cambia los sinónimos.
    pub fn con_sinonimos(mut self, sinonimos: Sinonimos) -> Self {
        self.sinonimos = Arc::new(sinonimos);
        self
    }
}

pub fn router(estado: Estado) -> Router {
    Router::new()
        .route("/", get(inicio))
        .route("/api/buscar", get(api_buscar))
        .route("/api/maquinas", get(api_maquinas))
        .route("/api/marcas", get(api_marcas))
        .route("/api/cruzadas", get(api_cruzadas))
        .route("/api/ficha", get(api_ficha))
        .route("/ficha/{maquina}", get(pagina_ficha))
        .route("/api/lectura", get(api_lectura))
        .route("/lectura/{maquina}", get(pagina_lectura))
        .route("/api/carpeta", get(api_carpeta))
        .route("/carpeta", get(pagina_carpeta))
        .route("/carpeta/{*ruta}", get(pagina_carpeta))
        .route("/api/tabla", get(api_tabla))
        .route("/tabla/{maquina}/{*archivo}", get(pagina_tabla))
        .route("/pdf/{maquina}/{*archivo}", get(pdf))
        .route("/static/{*ruta}", get(estatico))
        .route("/vendor/{*ruta}", get(vendor))
        .layer(middleware::from_fn(cabeceras))
        // HTML, JS, CSS y JSON comprimidos; los PDF no (ya lo van, y se
        // sirven por rangos)
        .layer(CompressionLayer::new().compress_when(
            DefaultPredicate::new().and(NotForContentType::const_new("application/pdf")),
        ))
        .with_state(estado)
}

/// Arranca el servidor (subcomando `serve`).
pub fn ejecutar(datos: &Path, indice: &Path, port: u16) -> Result<()> {
    let estado = Estado::new(datos, indice)?;
    if !indice.join("meta.json").is_file() {
        tracing::warn!(
            "no hay índice en {}; ejecuta `archivman index`",
            indice.display()
        );
    }
    let addr = SocketAddr::from((DIRECCION, port));
    tokio::runtime::Runtime::new()?.block_on(async move {
        let escucha = tokio::net::TcpListener::bind(addr)
            .await
            .with_context(|| format!("no se pudo escuchar en {addr}"))?;
        println!(
            "Escuchando en http://{addr} (datos: {})",
            estado.datos.display()
        );
        axum::serve(escucha, router(estado))
            .with_graceful_shutdown(parada())
            .await?;
        Ok(())
    })
}

async fn parada() {
    let ctrl_c = tokio::signal::ctrl_c();
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .expect("no se pudo escuchar SIGTERM");
    tokio::select! {
        _ = ctrl_c => {},
        _ = term.recv() => {},
    }
    tracing::info!("parando");
}

/// Host permitido: local o de la tailnet.
fn host_permitido(host: &str) -> bool {
    let nombre = if let Some(resto) = host.strip_prefix('[') {
        resto.split(']').next().unwrap_or("")
    } else {
        host.rsplit_once(':').map_or(host, |(h, _)| h)
    };
    let nombre = nombre.to_ascii_lowercase();
    matches!(nombre.as_str(), "localhost" | "127.0.0.1" | "::1") || nombre.ends_with(".ts.net")
}

async fn cabeceras(req: Request, next: Next) -> Response {
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    if !host_permitido(host) {
        return (StatusCode::FORBIDDEN, "Host no permitido").into_response();
    }
    let es_vendor = req.uri().path().starts_with("/vendor/");
    let mut resp = next.run(req).await;
    let h = resp.headers_mut();
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    // PDF.js trae su propia CSP en viewer.html.
    if !es_vendor {
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(CSP),
        );
    }
    resp
}

/// Archivo de la web o de PDF.js metido en el binario. Lleva un ETag (del
/// sha256 del contenido) para que el navegador reaproveche lo que ya tiene:
/// si coincide con `If-None-Match`, 304 sin cuerpo.
fn embebido(ruta: &str, peticion: &HeaderMap) -> Response {
    let Some(archivo) = Web::get(ruta) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // Débil: la compresión cambia los bytes, no el contenido
    let hash = archivo.metadata.sha256_hash();
    let etag = format!(
        "W/\"{}\"",
        hash[..12]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    );
    // El visor lleva nuestro script inyectado: se revalida siempre
    let cache = if ruta.starts_with("vendor/") && ruta != VISOR {
        CACHE_VENDOR
    } else {
        CACHE_PROPIO
    };
    let comunes = [
        (header::ETAG, etag.clone()),
        (header::CACHE_CONTROL, cache.to_string()),
    ];
    if coincide_etag(peticion, &etag) {
        return (StatusCode::NOT_MODIFIED, comunes).into_response();
    }
    let mut cuerpo = archivo.data;
    if ruta == VISOR {
        cuerpo = Cow::Owned(inyectar_visor(&cuerpo));
    }
    let tipo = archivo.metadata.mimetype();
    let tipo = if tipo == "application/javascript" {
        "text/javascript; charset=utf-8"
    } else {
        tipo
    };
    (
        [(header::CONTENT_TYPE, tipo.to_string())],
        comunes,
        Body::from(cuerpo.into_owned()),
    )
        .into_response()
}

/// ¿Trae la petición este ETag en `If-None-Match`? Comparación débil: sin
/// fijarse en `W/` (algunos proxies lo quitan o lo ponen).
fn coincide_etag(peticion: &HeaderMap, etag: &str) -> bool {
    let sin_w = |e: &str| e.trim().trim_start_matches("W/").to_string();
    let nuestro = sin_w(etag);
    peticion
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|e| e.trim() == "*" || sin_w(e) == nuestro)
}

/// Añade al visor de PDF.js nuestro script (ir a la página y resaltar).
fn inyectar_visor(html: &[u8]) -> Vec<u8> {
    let html = String::from_utf8_lossy(html);
    html.replacen(
        "</head>",
        "<link rel=\"stylesheet\" href=\"/static/buscador.css\" />\n\
         <link rel=\"stylesheet\" href=\"/static/visor.css\" />\n\
         <script src=\"/static/visor.js\" type=\"module\"></script>\n</head>",
        1,
    )
    .into_bytes()
}

async fn inicio(cab: HeaderMap) -> Response {
    embebido("index.html", &cab)
}

async fn estatico(RutaUrl(ruta): RutaUrl<String>, cab: HeaderMap) -> Response {
    embebido(&format!("static/{ruta}"), &cab)
}

async fn vendor(RutaUrl(ruta): RutaUrl<String>, cab: HeaderMap) -> Response {
    embebido(&format!("vendor/{ruta}"), &cab)
}

#[derive(Deserialize)]
struct ParamsBuscar {
    #[serde(default)]
    q: String,
    limite: Option<usize>,
    /// Solo esta máquina (carpeta o alias); vacío o ausente: todas.
    #[serde(default)]
    maquina: String,
    /// Solo dentro de esta carpeta o de este PDF, con su ruta exacta
    /// (`prensa15/puller`); vacío o ausente: en todo.
    #[serde(default)]
    dentro: String,
    /// Solo PDFs de este tipo (`electrico`...); vacío o ausente: todos.
    #[serde(default)]
    tipo: String,
}

#[derive(Serialize)]
struct TipoWeb {
    clave: &'static str,
    nombre: &'static str,
}

#[derive(Serialize)]
struct RespuestaMaquinas {
    maquinas: Vec<Maquina>,
    /// Tipos de PDF que hay en el índice.
    tipos: Vec<TipoWeb>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// Máquinas (con sus alias) y tipos del índice, para los selectores.
async fn api_maquinas(State(estado): State<Estado>) -> Response {
    let indice = estado.indice.clone();
    let res = tokio::task::spawn_blocking(move || {
        Ok::<_, anyhow::Error>((
            search::maquinas_con_alias(&indice)?,
            search::tipos(&indice)?,
        ))
    })
    .await;
    match res {
        Ok(Ok((maquinas, tipos))) => Json(RespuestaMaquinas {
            maquinas,
            tipos: tipos
                .into_iter()
                .map(|t| TipoWeb {
                    clave: t.clave(),
                    nombre: t.nombre(),
                })
                .collect(),
            error: None,
        })
        .into_response(),
        Ok(Err(e)) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(RespuestaMaquinas {
                maquinas: vec![],
                tipos: vec![],
                error: Some(format!("{e:#}")),
            }),
        )
            .into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Serialize)]
struct RespuestaBuscar {
    resultados: Vec<Resultado>,
    /// Palabras que no salen en ningún plano y lo que se ha buscado en su lugar.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    correcciones: Vec<Correccion>,
    /// «Sin X; resultados para Y», listo para enseñar.
    #[serde(skip_serializing_if = "Option::is_none")]
    aviso: Option<String>,
    /// Trozos de referencias o palabras y lo que los contiene (`KM3`: `11KM3`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    parciales: Vec<Parcial>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

async fn api_buscar(State(estado): State<Estado>, Query(p): Query<ParamsBuscar>) -> Response {
    let limite = p
        .limite
        .unwrap_or(LIMITE_POR_DEFECTO)
        .clamp(1, LIMITE_MAXIMO);
    let vacia = RespuestaBuscar {
        resultados: vec![],
        correcciones: vec![],
        parciales: vec![],
        aviso: None,
        error: None,
    };
    if p.q.trim().is_empty() {
        return Json(vacia).into_response();
    }
    let indice = estado.indice.clone();
    let sinonimos = estado.sinonimos.clone();
    let q = p.q.clone();
    let maquina = p.maquina.trim().to_string();
    let tipo = p.tipo.trim().to_string();
    let hay_indice = indice.join("meta.json").is_file();
    let res = tokio::task::spawn_blocking(move || {
        let carpeta = if maquina.is_empty() {
            None
        } else {
            Some(search::resolver_maquina(&indice, &maquina)?)
        };
        let tipo = if tipo.is_empty() {
            None
        } else {
            Some(search::resolver_tipo(&tipo)?)
        };
        let op = search::Opciones {
            maquina: carpeta.as_deref(),
            dentro: Some(p.dentro.as_str()).filter(|d| !d.is_empty()),
            tipo,
            sinonimos: &sinonimos,
            erratas: true,
            parciales: true,
            limite,
        };
        search::buscar_con(&indice, &q, &op)
    })
    .await;
    match res {
        Ok(Ok(b)) => Json(RespuestaBuscar {
            aviso: search::aviso_correcciones(&b.correcciones),
            resultados: b.resultados,
            correcciones: b.correcciones,
            parciales: b.parciales,
            error: None,
        })
        .into_response(),
        Ok(Err(e)) => {
            let estado_http = if hay_indice {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::SERVICE_UNAVAILABLE
            };
            let respuesta = RespuestaBuscar {
                error: Some(format!("{e:#}")),
                ..vacia
            };
            (estado_http, Json(respuesta)).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
struct ParamsMarcas {
    maquina: String,
    archivo: String,
    #[serde(default)]
    q: String,
}

/// Marcas de una página escaneada: caja en fracciones de la página.
#[derive(Serialize)]
struct Marca {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

#[derive(Serialize)]
struct PaginaMarcas {
    pagina: u64,
    marcas: Vec<Marca>,
}

/// Dónde está lo buscado en las páginas escaneadas (leídas con OCR) de un
/// PDF, para pintarlo en el lector. Páginas en orden; solo las que tienen
/// alguna marca. Sin OCR o sin páginas escaneadas: lista vacía.
async fn api_marcas(State(estado): State<Estado>, Query(p): Query<ParamsMarcas>) -> Response {
    let Some(ruta) = resolver_pdf(&estado.datos, &p.maquina, &p.archivo) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let terminos = tokens::terminos_consulta(&p.q);
    let Some(ocr) = estado.ocr.clone().filter(|_| !terminos.is_empty()) else {
        return Json(Vec::<PaginaMarcas>::new()).into_response();
    };
    let res = tokio::task::spawn_blocking(move || -> Result<Vec<PaginaMarcas>> {
        Ok(ocr
            .guardadas(&ruta)?
            .into_iter()
            .map(|(pagina, leida)| PaginaMarcas {
                pagina,
                marcas: ocr::marcas(&leida, &terminos)
                    .into_iter()
                    .map(|m| Marca {
                        x: m.x,
                        y: m.y,
                        w: m.w,
                        h: m.h,
                    })
                    .collect(),
            })
            .filter(|p| !p.marcas.is_empty())
            .collect())
    })
    .await;
    match res {
        Ok(Ok(paginas)) => Json(paginas).into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
struct ParamsCruzadas {
    maquina: String,
    archivo: String,
}

/// Referencias cruzadas de un PDF para el lector: por página, su número de
/// hoja y sus marcas (caja en fracciones, hoja, columna y página de destino).
/// Solo páginas con hoja o marcas; lista vacía si el PDF no tiene.
async fn api_cruzadas(State(estado): State<Estado>, Query(p): Query<ParamsCruzadas>) -> Response {
    if resolver_pdf(&estado.datos, &p.maquina, &p.archivo).is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let indice = estado.indice.clone();
    let res =
        tokio::task::spawn_blocking(move || search::cruzadas_pdf(&indice, &p.maquina, &p.archivo))
            .await;
    match res {
        Ok(Ok(paginas)) => Json(paginas).into_response(),
        Ok(Err(e)) => (StatusCode::SERVICE_UNAVAILABLE, format!("{e:#}")).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// Ruta segura a un archivo de una máquina dentro de la carpeta de datos, o
/// None. Ni `..`, ni rutas absolutas, ni ocultos, ni enlaces que salgan.
fn resolver_en_datos(datos: &Path, maquina: &str, archivo: &str) -> Option<PathBuf> {
    let relativa = Path::new(maquina).join(archivo);
    let partes_ok = relativa.components().all(|c| match c {
        Component::Normal(p) => !p.to_string_lossy().starts_with('.'),
        _ => false,
    });
    if !partes_ok || maquina.is_empty() || maquina.contains('/') {
        return None;
    }
    let real = datos.join(&relativa).canonicalize().ok()?;
    (real.starts_with(datos) && real.is_file()).then_some(real)
}

/// Ruta segura a un PDF dentro de la carpeta de datos, o None.
pub fn resolver_pdf(datos: &Path, maquina: &str, archivo: &str) -> Option<PathBuf> {
    let es_pdf = Path::new(archivo)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
    if !es_pdf {
        return None;
    }
    resolver_en_datos(datos, maquina, archivo)
}

/// Ruta segura a una hoja de cálculo dentro de la carpeta de datos, o None.
pub fn resolver_tabla(datos: &Path, maquina: &str, archivo: &str) -> Option<PathBuf> {
    if !tablas::es_tabla(archivo) {
        return None;
    }
    resolver_en_datos(datos, maquina, archivo)
}

/// Página que enseña una hoja de cálculo (el contenido lo pide tabla.js).
async fn pagina_tabla(cab: HeaderMap) -> Response {
    embebido("tabla.html", &cab)
}

#[derive(Deserialize)]
struct ParamsTabla {
    maquina: String,
    archivo: String,
    /// Nombre de la hoja; vacío o desconocido: la primera que tenga filas.
    #[serde(default)]
    hoja: String,
    /// Lo que se buscó, para marcarlo.
    #[serde(default)]
    q: String,
    /// Lo que se encontró en su lugar (sinónimos, erratas, trozos).
    #[serde(default)]
    e: String,
}

#[derive(Serialize)]
struct FilaWeb {
    n: u64,
    cabecera: bool,
    celdas: Vec<String>,
    /// Columnas (desde 0) con lo buscado.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    marcas: Vec<usize>,
}

#[derive(Serialize)]
struct RespuestaTabla {
    /// Nombres de todas las hojas con algo escrito, en orden.
    hojas: Vec<String>,
    /// La que se enseña; vacío si no hay ninguna.
    hoja: String,
    filas: Vec<FilaWeb>,
}

/// Una hoja de un libro, leída del archivo, con lo buscado marcado.
async fn api_tabla(State(estado): State<Estado>, Query(p): Query<ParamsTabla>) -> Response {
    let Some(ruta) = resolver_tabla(&estado.datos, &p.maquina, &p.archivo) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let res = tokio::task::spawn_blocking(move || -> Result<RespuestaTabla> {
        let mut hojas = tablas::leer(&ruta)?;
        hojas.retain(|h| !h.filas.is_empty());
        let nombres: Vec<String> = hojas.iter().map(|h| h.nombre.clone()).collect();
        let i = nombres.iter().position(|n| *n == p.hoja).unwrap_or(0);
        let Some(hoja) = hojas.into_iter().nth(i) else {
            return Ok(RespuestaTabla {
                hojas: nombres,
                hoja: String::new(),
                filas: Vec::new(),
            });
        };
        let terminos =
            |t: &str| -> BTreeSet<String> { tokens::terminos_consulta(t).into_iter().collect() };
        let contexto: BTreeSet<String> = std::iter::once(p.maquina.as_str())
            .chain(p.archivo.split('/').rev().skip(1))
            .flat_map(tokens::tokens_maquina)
            .map(|t| t.text)
            .collect();
        let marcas = tablas::marcas(&hoja, &terminos(&p.q), &terminos(&p.e), &contexto);
        Ok(RespuestaTabla {
            hojas: nombres,
            hoja: hoja.nombre,
            filas: hoja
                .filas
                .into_iter()
                .zip(marcas)
                .map(|(f, marcas)| FilaWeb {
                    n: f.n,
                    cabecera: f.cabecera,
                    celdas: f.celdas,
                    marcas,
                })
                .collect(),
        })
    })
    .await;
    match res {
        Ok(Ok(r)) => Json(r).into_response(),
        Ok(Err(e)) => (StatusCode::UNPROCESSABLE_ENTITY, format!("{e:#}")).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// Ruta segura a la `ficha.md` de una máquina, o None.
pub fn resolver_ficha(datos: &Path, maquina: &str) -> Option<PathBuf> {
    resolver_en_datos(datos, maquina, ficha::NOMBRE)
}

/// Página que enseña la ficha entera (el contenido lo pide ficha.js).
async fn pagina_ficha(cab: HeaderMap) -> Response {
    embebido("ficha.html", &cab)
}

#[derive(Deserialize)]
struct ParamsFicha {
    maquina: String,
}

#[derive(Serialize)]
struct RespuestaFicha {
    maquina: String,
    bloques: Vec<Bloque>,
}

/// La ficha de una máquina, en trozos (títulos, alias, notas...).
async fn api_ficha(State(estado): State<Estado>, Query(p): Query<ParamsFicha>) -> Response {
    let Some(ruta) = resolver_ficha(&estado.datos, &p.maquina) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let res = tokio::task::spawn_blocking(move || std::fs::read_to_string(ruta)).await;
    match res {
        Ok(Ok(texto)) => Json(RespuestaFicha {
            maquina: p.maquina,
            bloques: Ficha::leer(&texto).bloques,
        })
        .into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// Página con los documentos de funcionamiento de una máquina (la lista la
/// pide lectura.js).
async fn pagina_lectura(cab: HeaderMap) -> Response {
    embebido("lectura.html", &cab)
}

#[derive(Serialize)]
struct RespuestaLectura {
    maquina: String,
    documentos: Vec<search::DocLectura>,
}

/// Documentos de funcionamiento (`lectura/`) de una máquina, según el
/// índice; solo los que siguen dentro de la carpeta de datos. 404 si la
/// máquina no existe.
async fn api_lectura(State(estado): State<Estado>, Query(p): Query<ParamsFicha>) -> Response {
    let indice = estado.indice.clone();
    let datos = estado.datos.clone();
    let res = tokio::task::spawn_blocking(move || -> Result<Option<RespuestaLectura>> {
        if !search::maquinas(&indice)?.contains(&p.maquina) {
            return Ok(None);
        }
        let documentos = search::documentos_lectura(&indice, &p.maquina)?
            .into_iter()
            .filter(|d| resolver_pdf(&datos, &p.maquina, &d.archivo).is_some())
            .collect();
        Ok(Some(RespuestaLectura {
            maquina: p.maquina,
            documentos,
        }))
    })
    .await;
    match res {
        Ok(Ok(Some(r))) => Json(r).into_response(),
        Ok(Ok(None)) => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(e)) => (StatusCode::SERVICE_UNAVAILABLE, format!("{e:#}")).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// Página para moverse por las carpetas (el contenido lo pide carpeta.js).
async fn pagina_carpeta(cab: HeaderMap) -> Response {
    embebido("carpeta.html", &cab)
}

#[derive(Deserialize)]
struct ParamsCarpeta {
    /// `prensa15/puller`; vacía: la lista de máquinas.
    #[serde(default)]
    ruta: String,
}

#[derive(Serialize)]
struct RespuestaCarpeta {
    ruta: String,
    #[serde(flatten)]
    contenido: search::Carpeta,
}

/// Subcarpetas, PDFs y hojas de cálculo de una carpeta según el índice; solo
/// los archivos que siguen dentro de la carpeta de datos. 404 si la carpeta no existe.
async fn api_carpeta(State(estado): State<Estado>, Query(p): Query<ParamsCarpeta>) -> Response {
    let indice = estado.indice.clone();
    let datos = estado.datos.clone();
    let res = tokio::task::spawn_blocking(move || -> Result<Option<RespuestaCarpeta>> {
        let Some(mut contenido) = search::contenido_carpeta(&indice, &p.ruta)? else {
            return Ok(None);
        };
        let maquina = p.ruta.split('/').next().unwrap_or_default();
        contenido.pdfs.retain(|d| {
            let resolver = if d.tabla {
                resolver_tabla
            } else {
                resolver_pdf
            };
            resolver(&datos, maquina, &d.archivo).is_some()
        });
        Ok(Some(RespuestaCarpeta {
            ruta: p.ruta,
            contenido,
        }))
    })
    .await;
    match res {
        Ok(Ok(Some(r))) => Json(r).into_response(),
        Ok(Ok(None)) => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(e)) => (StatusCode::SERVICE_UNAVAILABLE, format!("{e:#}")).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn pdf(
    State(estado): State<Estado>,
    RutaUrl((maquina, archivo)): RutaUrl<(String, String)>,
    req: Request,
) -> Response {
    let Some(ruta) = resolver_pdf(&estado.datos, &maquina, &archivo) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // ServeFile responde a peticiones por rangos (206) para PDFs pesados.
    match ServeFile::new(ruta).oneshot(req).await {
        Ok(resp) => resp.map(Body::new),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts() {
        for ok in [
            "127.0.0.1:8080",
            "localhost:8080",
            "localhost",
            "[::1]:8080",
            "igtoo.tail1234.ts.net",
            "IGTOO.TAIL1234.TS.NET:443",
        ] {
            assert!(host_permitido(ok), "{ok}");
        }
        for mal in [
            "",
            "evil.com",
            "127.0.0.1.evil.com",
            "ts.net.evil.com",
            "192.168.1.5:8080",
        ] {
            assert!(!host_permitido(mal), "{mal}");
        }
    }

    #[test]
    fn visor_lleva_nuestro_script() {
        let html = inyectar_visor(b"<html><head><title>x</title></head><body></body></html>");
        let html = String::from_utf8(html).unwrap();
        assert!(html.contains("/static/visor.js"));
        assert!(html.find("visor.js").unwrap() < html.find("</head>").unwrap());
    }
}
