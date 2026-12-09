//! Servidor web: página de búsqueda, API, PDFs y lector PDF.js.
//!
//! Seguridad:
//! - Solo escucha en 127.0.0.1; se expone con `tailscale serve`, nunca `funnel`.
//! - Solo sirve PDFs que, resueltos de verdad (sin `..` ni enlaces), estén
//!   dentro de la carpeta de datos.
//! - Solo acepta Host local o de la tailnet (*.ts.net): evita DNS rebinding.

use std::borrow::Cow;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};
use axum::Router;
use axum::body::Body;
use axum::extract::{Path as RutaUrl, Query, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::get;
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};
use tower::ServiceExt;
use tower_http::services::ServeFile;

use crate::ocr::{self, Ocr};
use crate::search::{self, Resultado};
use crate::tokens;

/// Solo se escucha en local; se expone con `tailscale serve`, nunca con `funnel`.
const DIRECCION: Ipv4Addr = Ipv4Addr::LOCALHOST;
const LIMITE_POR_DEFECTO: usize = 30;
const LIMITE_MAXIMO: usize = 200;
const VISOR: &str = "vendor/pdfjs/web/viewer.html";
const CSP: &str = "default-src 'self'; img-src 'self' data:; style-src 'self'; \
                   script-src 'self'; frame-ancestors 'none'; base-uri 'none'; \
                   form-action 'self'";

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
}

impl Estado {
    /// Con la caché de OCR por defecto, si tesseract está instalado.
    pub fn new(datos: &Path, indice: &Path) -> Result<Self> {
        let datos = datos
            .canonicalize()
            .with_context(|| format!("no existe la carpeta de datos {}", datos.display()))?;
        Ok(Self {
            datos: Arc::new(datos),
            indice: Arc::new(indice.to_path_buf()),
            ocr: Ocr::nuevo(&ocr::cache_por_defecto()).ok().map(Arc::new),
        })
    }

    /// Cambia el OCR con el que se leen las marcas (otra caché, o ninguno).
    pub fn con_ocr(mut self, ocr: Option<Ocr>) -> Self {
        self.ocr = ocr.map(Arc::new);
        self
    }
}

pub fn router(estado: Estado) -> Router {
    Router::new()
        .route("/", get(inicio))
        .route("/api/buscar", get(api_buscar))
        .route("/api/maquinas", get(api_maquinas))
        .route("/api/marcas", get(api_marcas))
        .route("/pdf/{maquina}/{*archivo}", get(pdf))
        .route("/static/{*ruta}", get(estatico))
        .route("/vendor/{*ruta}", get(vendor))
        .layer(middleware::from_fn(cabeceras))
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

fn embebido(ruta: &str) -> Response {
    let Some(archivo) = Web::get(ruta) else {
        return StatusCode::NOT_FOUND.into_response();
    };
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
        [
            (header::CONTENT_TYPE, tipo.to_string()),
            (header::CACHE_CONTROL, "no-cache".to_string()),
        ],
        Body::from(cuerpo.into_owned()),
    )
        .into_response()
}

/// Añade al visor de PDF.js nuestro script (ir a la página y resaltar).
fn inyectar_visor(html: &[u8]) -> Vec<u8> {
    let html = String::from_utf8_lossy(html);
    html.replacen(
        "</head>",
        "<link rel=\"stylesheet\" href=\"/static/visor.css\" />\n\
         <script src=\"/static/visor.js\" type=\"module\"></script>\n</head>",
        1,
    )
    .into_bytes()
}

async fn inicio() -> Response {
    embebido("index.html")
}

async fn estatico(RutaUrl(ruta): RutaUrl<String>) -> Response {
    embebido(&format!("static/{ruta}"))
}

async fn vendor(RutaUrl(ruta): RutaUrl<String>) -> Response {
    embebido(&format!("vendor/{ruta}"))
}

#[derive(Deserialize)]
struct ParamsBuscar {
    #[serde(default)]
    q: String,
    limite: Option<usize>,
    /// Solo esta máquina (carpeta); vacío o ausente: todas.
    #[serde(default)]
    maquina: String,
}

#[derive(Serialize)]
struct RespuestaMaquinas {
    maquinas: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// Lista de máquinas del índice, para el selector de la página.
async fn api_maquinas(State(estado): State<Estado>) -> Response {
    let indice = estado.indice.clone();
    match tokio::task::spawn_blocking(move || search::maquinas(&indice)).await {
        Ok(Ok(maquinas)) => Json(RespuestaMaquinas {
            maquinas,
            error: None,
        })
        .into_response(),
        Ok(Err(e)) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(RespuestaMaquinas {
                maquinas: vec![],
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
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

async fn api_buscar(State(estado): State<Estado>, Query(p): Query<ParamsBuscar>) -> Response {
    let limite = p
        .limite
        .unwrap_or(LIMITE_POR_DEFECTO)
        .clamp(1, LIMITE_MAXIMO);
    if p.q.trim().is_empty() {
        return Json(RespuestaBuscar {
            resultados: vec![],
            error: None,
        })
        .into_response();
    }
    let indice = estado.indice.clone();
    let q = p.q.clone();
    let maquina = p.maquina.trim().to_string();
    let hay_indice = indice.join("meta.json").is_file();
    let res = tokio::task::spawn_blocking(move || {
        let carpeta = if maquina.is_empty() {
            None
        } else {
            Some(search::resolver_maquina(&indice, &maquina)?)
        };
        search::buscar_en(&indice, &q, carpeta.as_deref(), limite)
    })
    .await;
    match res {
        Ok(Ok(resultados)) => Json(RespuestaBuscar {
            resultados,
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
                resultados: vec![],
                error: Some(format!("{e:#}")),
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

/// Ruta segura a un PDF dentro de la carpeta de datos, o None.
pub fn resolver_pdf(datos: &Path, maquina: &str, archivo: &str) -> Option<PathBuf> {
    let relativa = Path::new(maquina).join(archivo);
    let partes_ok = relativa.components().all(|c| match c {
        Component::Normal(p) => !p.to_string_lossy().starts_with('.'),
        _ => false,
    });
    let es_pdf = relativa
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
    if !partes_ok || !es_pdf || maquina.contains('/') {
        return None;
    }
    let real = datos.join(&relativa).canonicalize().ok()?;
    (real.starts_with(datos) && real.is_file()).then_some(real)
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
